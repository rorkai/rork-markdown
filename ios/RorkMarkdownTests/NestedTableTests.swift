import RorkMarkdown
import Testing
import UIKit

@MainActor
private func laidOutReply(
    _ text: String,
    engine: TextEngine = .core,
    style: LayoutStyle = TextSize.standard.style,
    isComplete: Bool = true
) async -> ReplyDocument {
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: style,
        laysOutTextWithCore: engine.laysOutTextWithCore
    )
    document.update(text: text, isComplete: isComplete)
    await document.layout.laidOut()
    return document
}

@MainActor
private func cards(of reply: ReplyLayout) -> [PlacedCard] {
    reply.cards(in: CGRect(x: 0, y: -1, width: reply.width, height: reply.height + 2))
}

/// One part of a reply as the reader sees it.
private struct Part: Equatable {
    let text: String
    let isMarker: Bool
    let top: CGFloat
    let height: CGFloat
    let caretAtEnd: CGRect
    let card: CGRect?
}

@MainActor
private func parts(of reply: ReplyLayout) -> [Part] {
    let cards = cards(of: reply)
    return reply.allUnits().map { unit in
        Part(
            text: unit.layout.copiedText(in: 0..<unit.layout.textLength) ?? "",
            isMarker: unit.isMarker,
            top: unit.top,
            height: unit.layout.height,
            caretAtEnd: unit.layout.caretRect(at: unit.layout.textLength),
            card: cards.first { $0.id == unit.card }?.frame
        )
    }
}

private let nestedReplies = [
    """
    Steps

    1. Buy a gauge

       | Gauge | Price |
       | --- | --: |
       | Tipping | 40 |
       | Optical | 85 |

       and mount it.
    2. | Day |
       | --- |
       | One |
    3. Done
    """,
    """
    > A quote
    >
    > | Day | Rain |
    > | --- | --- |
    > | One | 4.2 |
    >
    > - Gauge | Price
    >   --- | ---
    >   Tipping | 40
    > - Another one
    """,
    """
    9. | Day |
       | --- |
       | One |
    10. \u{5D0}\u{5D1}\u{5D2}

        | \u{5D0}\u{5D1} | \u{5D2} |
        | --- | --- |
        | \u{5D3} | 4.2 |

        ```
        ten
        ```
    """,
]

@MainActor
@Test(
    "A streamed list or quote shows its tables as the whole one does",
    arguments: nestedReplies,
    TextEngine.allCases
)
func streamedNestedTablesMatchWholeOnes(text: String, engine: TextEngine) async {
    let streamed = await laidOutReply("", engine: engine, isComplete: false)
    var end = text.startIndex
    var step = 0
    while end < text.endIndex {
        step += 1
        end = text.index(end, offsetBy: 1 + step % 5, limitedBy: text.endIndex) ?? text.endIndex
        let shown = String(text[..<end])
        streamed.update(text: shown, isComplete: end == text.endIndex)
        await streamed.layout.laidOut()
        let whole = await laidOutReply(shown, engine: engine, isComplete: end == text.endIndex)
        #expect(parts(of: streamed.layout) == parts(of: whole.layout), "\(shown)")
    }
}

@MainActor
@Test(
    "A table in a list or a quote starts at the text, and its columns fit the room beside it",
    arguments: [TextSize.standard, .largest],
    TextEngine.allCases
)
func nestedTableStartsAtTheText(size: TextSize, engine: TextEngine) async throws {
    let notes = Array(repeating: "note", count: 40).joined(separator: " ")
    let table = ["| A | B |", "| --- | --- |", "| a | \(notes) |"]
    for (first, indent) in [("1. Text", "   "), ("> Text", "> "), ("- One\n  - Text", "    ")] {
        let text = ([first, indent] + table.map { indent + $0 }).joined(separator: "\n")
        let reply = await laidOutReply(text, engine: engine, style: size.style).layout
        let card = try #require(cards(of: reply).first)
        let above = try #require(reply.allUnits().first)
        let offset = (above.layout.text as NSString).range(of: "Text").location
        let start = above.layout.caretRect(at: offset).minX
        #expect(abs(card.frame.minX - start) <= 1, "\(text)")
        #expect(card.frame.maxX > reply.width - 2 && card.frame.maxX <= reply.width)
        #expect(card.content.lowerBound == card.frame.minX)
        #expect(size == .largest || card.content.upperBound == card.frame.maxX)
    }
}

@MainActor
@Test("A narrow table lies beside the text of its list also when it runs the other way")
func narrowNestedTableLiesBesideItsText() async throws {
    let hebrew = "\u{5D0}\u{5D1}"
    for (text, header) in [("Text", hebrew), (hebrew, "Day")] {
        let reply = await laidOutReply("- \(text)\n\n  | \(header) |\n  | --- |\n  | 1 |").layout
        let card = try #require(cards(of: reply).first)
        let above = try #require(reply.allUnits().first)
        let start = above.layout.caretRect(at: "•\t".utf16.count).minX
        let edge = text == "Text" ? card.frame.minX : card.frame.maxX
        #expect(abs(edge - start) <= 1)
        #expect(card.frame.width < reply.width / 2)
    }
}

@MainActor
@Test("A wide table in a list scrolls from the side that its first column lies on")
func wideNestedTableScrollsWithinItsCard() async throws {
    let separator = "|" + String(repeating: " --- |", count: 8)
    let leftToRight = "|" + String(repeating: " Column |", count: 8)
    let rightToLeft = "|" + String(repeating: " \u{5D0}\u{5D1}\u{5D2}\u{5D3}\u{5D4} |", count: 8)
    let reply = await laidOutReply("- Text\n\n  \(leftToRight)\n  \(separator)").layout
    let card = try #require(cards(of: reply).first)
    #expect(card.frame.minX > 0 && card.frame.maxX == reply.width)
    #expect(card.content.lowerBound == card.frame.minX)
    #expect(card.content.upperBound > reply.width)

    let mirroredText = "- \u{5D0}\u{5D1}\u{5D2}\n\n  \(rightToLeft)\n  \(separator)"
    let mirrored = await laidOutReply(mirroredText).layout
    let mirroredCard = try #require(cards(of: mirrored).first)
    #expect(mirroredCard.frame.minX == 0)
    #expect(mirroredCard.frame.maxX == mirrored.width - card.frame.minX)
    #expect(mirroredCard.content.upperBound == mirroredCard.frame.maxX)
    #expect(mirroredCard.content.lowerBound < 0)
}

@MainActor
@Test(
    "A long press beside a scrolled card finds a word that shows",
    arguments: [
        "> ```\n> // \(String(repeating: "rain = step(4) ", count: 12))\n> ```",
        "- Text\n\n  \(String(repeating: "| Rain gauge ", count: 12))|\n  \(String(repeating: "| --- ", count: 12))|",
        "- אב\n\n  \(String(repeating: "| מחירים ", count: 12))|\n  \(String(repeating: "| --- ", count: 12))|",
        "- Text\n\n  \(String(repeating: "| Long heading<br>A | B ", count: 6))|\n  \(String(repeating: "| --- ", count: 12))|",
    ],
    TextEngine.allCases
)
func longPressBesideAScrolledCardFindsShownWord(text: String, engine: TextEngine) async throws {
    let reply = await laidOutReply(text, engine: engine).layout
    let card = try #require(cards(of: reply).first)
    let isRightToLeft = card.content.lowerBound < card.frame.minX
    let hidden = card.content.upperBound - card.content.lowerBound - card.frame.width
    try #require(hidden > 200)
    let line = try #require(reply.allUnits().first { $0.card == card.id })
    let y = line.top + line.layout.height * 0.6
    let beside = CGPoint(x: isRightToLeft ? reply.width : 0, y: y)
    let edge = CGPoint(x: isRightToLeft ? card.frame.maxX - 2 : card.frame.minX + 2, y: y)
    #expect(abs(beside.x - edge.x) > 10)
    #expect(reply.closestPosition(to: beside) == reply.closestPosition(to: edge))
    let letters = line.layout.text.utf16.enumerated()
        .filter { Unicode.Scalar($1).map(CharacterSet.alphanumerics.contains) ?? false }
        .map(\.offset)
    for distance in stride(from: 0, through: hidden, by: 4) {
        let offsets = [card.id: isRightToLeft ? -distance : distance]
        let caret = try #require(reply.closestPosition(to: beside, scrolledBy: offsets)).offset
        let sides = [caret - 1, caret].filter { $0 >= 0 }
        var word = sides.filter(letters.contains)
        if word.isEmpty {
            word = letters.last { $0 < caret }.map { [$0] } ?? sides
        }
        let shows = word.contains { character in
            let ends = [character, character + 1].map {
                ReplyTextPosition(unit: line.id, offset: $0)
            }
            return reply.selectionRects(from: ends[0], to: ends[1], scrolledBy: offsets)
                .contains { $0.rect.width > 0 }
        }
        #expect(shows)
    }
}

@MainActor
@Test(
    "A touch beside a card reaches the bracket before an invisible character",
    arguments: TextEngine.allCases
)
func touchBesideACardReachesTheLastBracket(engine: TextEngine) async throws {
    let text = "> | Price (USD)\u{200B} |\n> | --- |\n> | 20 |"
    let reply = await laidOutReply(text, engine: engine).layout
    let card = try #require(cards(of: reply).first)
    let header = try #require(reply.allUnits().first { $0.card == card.id })
    let y = header.top + header.layout.height / 2
    let caret = try #require(reply.closestPosition(to: CGPoint(x: reply.width, y: y))).offset
    #expect(card.frame.maxX < reply.width)
    #expect(caret >= "Price (USD)".utf16.count)
}

@MainActor
@Test(
    "The marker of an item that starts with a table sits on the baseline of the header row",
    arguments: TextEngine.allCases
)
func markerSitsBesideTheHeaderRow(engine: TextEngine) async throws {
    let text = "1. | Day |\n   | --- |\n   | One |\n2. Text"
    let units = await laidOutReply(text, engine: engine).layout.allUnits()
    try #require(units.map(\.isMarker) == [true, false, false, false])
    let baselines = try units.prefix(2).map {
        try $0.top + #require($0.layout.lines.first).baseline
    }
    #expect(abs(baselines[0] - baselines[1]) <= 0.5)
}

@MainActor
@Test("A marker that is higher than the header row stays below the text above it")
func highMarkerStaysBelowTheTextAbove() async throws {
    var style = TextSize.largest.style
    style.table.font = .systemFont(ofSize: 8)
    let text = "1. Text\n2. | Day |\n   | --- |\n   | One |"
    let reply = await laidOutReply(text, style: style).layout
    let units = reply.allUnits()
    let marker = try #require(units.first { $0.isMarker })
    let above = try #require(units.first)
    let card = try #require(cards(of: reply).first)
    #expect(marker.top < card.frame.minY)
    #expect(marker.top >= above.top + above.layout.height)
    let edge = CGRect(x: 0, y: marker.top, width: 1, height: 1)
    #expect(reply.units(in: edge).contains { $0.isMarker })

    style.table.cellPadding = .zero
    style.table.spacingBelow = 0
    let short = await laidOutReply("1. | Day |\n   | --- |\n2. Text", style: style).layout
    let shortUnits = short.allUnits()
    let shortMarker = try #require(shortUnits.first)
    let below = try #require(shortUnits.last)
    #expect(shortMarker.isMarker && below.layout.text.contains("Text"))
    #expect(below.top >= shortMarker.top + shortMarker.layout.height)

    let quoted = await laidOutReply("> 1. | Day |\n>    | --- |", style: style).layout
    let quotedMarker = try #require(quoted.allUnits().first)
    let rule = try #require(quoted.backgrounds(in: CGRect(x: 0, y: 0, width: 9, height: 9)).first)
    #expect(quotedMarker.isMarker && rule.frame.minY == quotedMarker.top)
}

@MainActor
@Test("A table in a quote gets an estimated height from the font of the quote")
func estimateOfQuotedTableFollowsTheQuote() {
    let table = "| Day |\n| --- |\n| One |"
    var style = TextSize.standard.style
    style.quoteIndent = 0
    style.quoteRuleWidth = 0
    style.quoteFont = .systemFont(ofSize: 50)
    var tableStyle = style
    tableStyle.table.font = style.quoteFont
    let quoted = "> " + table.replacing("\n", with: "\n> ")
    let heights = [(quoted, style), (table, tableStyle)].map { text, style in
        let document = ReplyDocument(
            width: LayoutSample.width,
            style: style,
            laysOutTextWithCore: true
        )
        document.update(text: text, isComplete: true)
        return document.layout.height
    }
    #expect(heights[0] == heights[1])
}

@MainActor
@Test(
    "Text that turns into a table does not show beside the table",
    arguments: [
        ("- Day | Rain\n", ["•", "Day\tRain"]),
        ("- First\n- Day | Rain\n", ["•\tFirst", "•\tDay | Rain"]),
    ]
)
func textDoesNotShowBesideItsTable(text: String, shown: [String]) async {
    let jobs = HeldJobs()
    jobs.isHolding = false
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: true,
        schedule: jobs.schedule
    )
    document.update(text: text, isComplete: false)
    await document.layout.laidOut()
    document.layout.didDraw()
    document.layout.synchronousBudget = .seconds(60)
    jobs.isHolding = true
    document.update(text: text + "  --- | ---\n", isComplete: false)
    document.layout.ensureLayout(in: 0..<800)
    let texts = parts(of: document.layout).map {
        $0.text.trimmingCharacters(in: .whitespacesAndNewlines)
    }
    #expect(texts == shown)
}

@MainActor
@Test("A reply takes a new width while the item that the reader sees turns into a table")
func newWidthArrivesWhileAnItemTurnsIntoATable() async throws {
    let jobs = HeldJobs()
    jobs.isHolding = false
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: true,
        schedule: jobs.schedule
    )
    let reply = document.layout
    let text = "- First\n- Day | Rain\n"
    document.update(text: text, isComplete: false)
    await reply.laidOut()
    reply.didDraw()
    reply.estimatesNewWidths = true
    jobs.isHolding = true
    document.update(text: text + "  --- | ---\n", isComplete: false)
    let item = try #require(reply.allUnits().last)
    reply.anchor = item.top + 1

    reply.setWidth(LayoutSample.width / 2)
    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    #expect(parts(of: reply).map(\.text).last?.hasSuffix("Rain") == true)
    #expect(reply.anchor > 0 && reply.anchor < reply.height)
}

@MainActor
@Test("A layout of the text before a table came does not show when it ends after the table came")
func lateLayoutDoesNotShowBesideItsTable() async {
    let jobs = HeldJobs()
    jobs.isHolding = false
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: true,
        schedule: jobs.schedule
    )
    document.update(text: "- Day", isComplete: false)
    await document.layout.laidOut()
    document.layout.didDraw()
    jobs.isHolding = true
    document.update(text: "- Day | Rain\n", isComplete: false)
    jobs.startNext()
    document.update(text: "- Day | Rain\n  --- | ---\n", isComplete: false)
    await jobs.held()
    document.layout.ensureLayout(in: 0..<800)
    #expect(parts(of: document.layout).map(\.text) == ["•\t", "Day\tRain"])
}

@MainActor
@Test("The first layout of a list does not show text that has turned into a table since")
func lateFirstLayoutDoesNotShowBesideItsTable() async {
    let jobs = HeldJobs()
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: true,
        schedule: jobs.schedule
    )
    let path = String(repeating: "a", count: ReplyLayout.largestSynchronousUnit)
    let text = "1. [First](https://example.com/\(path))\n2. Day | Rain\n"
    document.update(text: text, isComplete: false)
    jobs.startNext()
    document.update(text: text + "   --- | ---\n", isComplete: false)
    document.layout.ensureLayout(in: 0..<800)
    await jobs.held()
    document.layout.ensureLayout(in: 0..<800)
    #expect(parts(of: document.layout).map(\.text) == ["2.\t", "Day\tRain"])
    jobs.isHolding = false
    jobs.startNext()
    await document.layout.laidOut()
    #expect(parts(of: document.layout).map(\.text) == ["1.\tFirst", "2.\t", "Day\tRain"])
}

@MainActor
@Test("A table whose first layout runs while text arrives below it shows after that layout")
func tableShowsWhenTextArrivesDuringItsFirstLayout() async {
    let jobs = HeldJobs()
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: true,
        schedule: jobs.schedule
    )
    let table = "> | Day |\n> | --- |\n>\n"
    document.update(text: table, isComplete: false)
    jobs.startNext()
    document.update(text: table + "> After\n", isComplete: false)
    jobs.isHolding = false
    jobs.startNext()
    await document.layout.laidOut()
    #expect(parts(of: document.layout).map(\.text) == ["Day", "After"])
}

@MainActor
@Test(
    "The header row decides the side of the marker in a list that holds only a table",
    arguments: ["1", "1<br>2", "1<br\(String(repeating: " ", count: 20))>2", "\u{2066}1"]
)
func headerRowDecidesTheSideOfItsMarker(first: String) async throws {
    let table = "| \(first) | \u{5D0}\u{5D1} |\n  | --- | --- |\n  | 2 | 3 |"
    let reply = await laidOutReply("- \(table)").layout
    let card = try #require(cards(of: reply).first)
    let marker = try #require(reply.allUnits().first { $0.isMarker })
    let bullet = try #require(marker.layout.frames(of: [0..<1]).joined().first)
    #expect(card.frame.maxX < reply.width)
    #expect(bullet.minX >= card.frame.maxX)
}

@MainActor
@Test("The text of a table in a quote looks like the quote where the table's style sets nothing")
func quotedTableLooksLikeTheQuote() async throws {
    let table = "| Day |\n| --- |\n| One |"
    let quoted = "> " + table.replacing("\n", with: "\n> ")
    let style = TextSize.standard.style
    var large = style
    large.quoteFont = .systemFont(ofSize: 21)
    large.quoteLineHeight = .exact(points: 40)
    var own = large
    own.table.font = .systemFont(ofSize: 13)
    own.table.color = .systemIndigo
    own.table.lineHeight = .exact(points: 30)
    var looks: [[CGFloat]] = []
    var colors: [Set<UIColor>] = []
    for (text, style) in [(table, large), (quoted, style), (quoted, large), (quoted, own)] {
        let rows = await laidOutReply(text, style: style).layout.allUnits().compactMap {
            $0.layout as? TableRowLayout
        }
        try #require(rows.count == 2)
        let runs = rows.map { $0.glyphRuns(lines: $0.lines.indices) }
        colors.append(Set(runs.joined().map(\.color)))
        try looks.append([#require(runs[1].first).font.pointSize, rows[1].lines[0].bounds.height])
    }
    let body = style.body.font.pointSize
    #expect(looks.map { $0[0] } == [body, body, 21, 13])
    #expect(looks.map { $0[1] }.suffix(2) == [40, 30])
    #expect(
        colors == [
            [style.body.color], [style.quoteTextColor], [style.quoteTextColor], [.systemIndigo],
        ]
    )
}

@MainActor
@Test("VoiceOver reads the number of an item before the table that the item starts with")
func voiceOverReadsNumbersBesideTables() async throws {
    let table = "| Day | Rain |\n   | --- | --- |\n   | One | 4.2 |"
    let hosted = try await HostedSurface(text: "1. \(table)\n2. Text", drawsTextWithMetal: false)
    let elements = hosted.surface.accessibilityElements ?? []
    try #require(elements.count == 3)
    #expect((elements[0] as? UIAccessibilityElement)?.accessibilityLabel == "1.")
    let element = try #require(elements[1] as? TableElement)
    #expect(element.accessibilityRowCount() == 2)
    #expect(element.accessibilityColumnCount() == 2)
}

@MainActor
@Test("VoiceOver says whether a task is done that starts with a table")
func voiceOverReadsTasksBesideTables() async throws {
    let text = "- [x]\n\n  | Day |\n  | --- |\n- [ ] Text"
    let hosted = try await HostedSurface(text: text, drawsTextWithMetal: false)
    let elements = (hosted.surface.accessibilityElements ?? []).map {
        $0 as? UIAccessibilityElement
    }
    #expect(elements.map { $0?.accessibilityLabel } == [nil, nil, "Text"])
    #expect(elements.map { $0?.accessibilityValue } == ["checked", nil, "not checked"])

    let russian = "- [x]\n\n  | Спальный мешок и палатка |\n  | --- |"
    let other = try await HostedSurface(text: russian, drawsTextWithMetal: false)
    let task = other.surface.accessibilityElements?.first as? UIAccessibilityElement
    #expect(task?.accessibilityValue == "отмечено")
}

@MainActor
@Test(
    "The number of an item keeps its element when text in a quote or a nested list becomes a table"
)
func numbersKeepTheirElements() async throws {
    for (text, indent) in [
        ("> 1. First\n> 2. Day | Rain\n", ">    "), ("1. A\n   1. B | C\n", "      "),
    ] {
        let hosted = try await HostedSurface(
            text: text,
            drawsTextWithMetal: false,
            isComplete: false,
            laysOutTextWithCore: true
        )
        let known = hosted.surface.accessibilityElements?.compactMap { $0 as? NSObject } ?? []
        hosted.document.update(text: text + indent + "--- | ---\n", isComplete: false)
        await hosted.document.layout.laidOut()
        hosted.surface.layoutIfNeeded()
        let elements = hosted.surface.accessibilityElements?.compactMap { $0 as? NSObject } ?? []
        try #require(known.count == 2 && elements.count == 3)
        #expect(known[0] === elements[0] && known[1] === elements[1])
        #expect(elements[1].accessibilityLabel?.hasSuffix(".") == true)
    }
}
