import RorkMarkdown
import SwiftUI
import Testing
import UIKit

@MainActor
private func laidOutReply(
    _ text: String,
    engine: TextEngine,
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

/// Returns the text that a copy of the whole reply holds.
@MainActor
private func copiedText(of reply: ReplyLayout) throws -> String {
    try reply.copiedText(from: #require(reply.textStart), to: #require(reply.textEnd))
}

/// Returns the distance from the top of the reply to the baseline of a unit's first line.
@MainActor
private func firstBaseline(of unit: PlacedUnit) throws -> CGFloat {
    try unit.top + #require(unit.layout.lines.first).baseline
}

/// One part of a reply as the reader sees it.
private struct Part: Equatable {
    let text: String
    let isMarker: Bool
    let top: CGFloat
    let height: CGFloat
    let ink: CGRect
    let caretAtEnd: CGRect
    let card: CGRect?
    let language: String?
}

@MainActor
private func parts(of reply: ReplyLayout) -> [Part] {
    let cards = cards(of: reply)
    return reply.allUnits().map { unit in
        let card = cards.first { $0.id == unit.card }
        return Part(
            text: unit.layout.copiedText(in: 0..<unit.layout.textLength) ?? "",
            isMarker: unit.isMarker,
            top: unit.top,
            height: unit.layout.height,
            ink: unit.layout.drawingBounds,
            caretAtEnd: unit.layout.caretRect(at: unit.layout.textLength),
            card: card?.frame,
            language: card?.language
        )
    }
}

private let nestedReplies = [
    """
    Steps

    1. Open the file

       ```swift
       let a = 1
       let b = 2
       ```

       and read it.
    2. ```
       plain
       ```
    3. Done

    After
    """,
    """
    > A quote
    >
    > ```sh
    > make
    > ```
    >
    > - An item in the quote
    >   ```sh
    >   make test
    >   ```
    > - Another one
    """,
    """
    - One
      - Two
        - ~~~ruby
          puts 1
          ~~~
        - Three

          ```
          a
          ```

          ```
          b
          ```
    - Four
    """,
    """
    9. ```
       nine
       ```
    10. ```
        ten
        ```
    11. - ```
          eleven
          ```
    """,
    """
    1. ```swift
       let a = 1
       ```

       \u{5D0}\u{5D1}\u{5D2}

       ```swift
       let b = 2
       ```
    """,
    """
    - One

      98. Two

          ```
          two
          ```

      99. Three
      100. Four

    - Five more words
    """,
]

@MainActor
@Test(
    "A streamed list or quote shows its code blocks as the whole one does",
    arguments: nestedReplies,
    TextEngine.allCases
)
func streamedCardsMatchWholeOnes(text: String, engine: TextEngine) async {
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
    "The card of a code block in a list or a quote starts at the text and ends at the reply's edge",
    arguments: [TextSize.standard, .largest],
    TextEngine.allCases
)
func nestedCardStartsAtTheText(size: TextSize, engine: TextEngine) async throws {
    for text in [
        "1. Text\n\n   ```\n   a\n   ```", "> Text\n>\n> ```\n> a\n> ```",
        "- One\n  - Text\n\n    ```\n    a\n    ```",
    ] {
        let reply = await laidOutReply(text, engine: engine, style: size.style).layout
        let card = try #require(cards(of: reply).first)
        let units = reply.allUnits()
        let above = try #require(units.first)
        let offset = (above.layout.text as NSString).range(of: "Text").location
        let start = above.layout.caretRect(at: offset).minX
        #expect(abs(card.frame.minX - start) <= 1, "\(text)")
        #expect(card.frame.maxX == reply.width)
        let code = try #require(units.last)
        #expect(code.layout.caretRect(at: 0).minX > card.frame.minX)
    }
}

@MainActor
@Test(
    "A card nested in many lists keeps three fifths of the reply's width",
    arguments: TextEngine.allCases
)
func deeplyNestedCardKeepsItsWidth(engine: TextEngine) async throws {
    var text = ""
    for level in 0..<12 {
        text += String(repeating: "  ", count: level) + "- Level\n"
    }
    let indent = String(repeating: "  ", count: 12)
    text += "\n\(indent)```\n\(indent)a\n\(indent)```"
    let reply = await laidOutReply(text, engine: engine).layout
    #expect(try #require(cards(of: reply).first).frame.minX == reply.width * 2 / 5)
}

@MainActor
@Test("A right-to-left list mirrors the card inside it", arguments: TextEngine.allCases)
func rightToLeftListMirrorsTheCard(engine: TextEngine) async throws {
    let leftToRight = await laidOutReply("1. Text\n\n   ```\n   a\n   ```", engine: engine).layout
    let rightToLeft = await laidOutReply(
        "1. \u{5D0}\u{5D1}\u{5D2}\n\n   ```\n   a\n   ```\n2. ```\n   b\n   ```",
        engine: engine
    ).layout
    let frame = try #require(cards(of: leftToRight).first).frame
    let mirrored = try #require(cards(of: rightToLeft).first).frame
    #expect(mirrored.minX == 0)
    #expect(abs(mirrored.maxX - (rightToLeft.width - frame.minX)) <= 1)
    #expect(try #require(cards(of: rightToLeft).first).content.upperBound == mirrored.maxX)
    let marker = try #require(rightToLeft.allUnits().first { $0.isMarker })
    let number = try #require(marker.layout.frames(of: [0..<2]).joined().first)
    #expect(number.minX >= mirrored.maxX)
    #expect(number.maxX <= rightToLeft.width)
}

@MainActor
@Test("A card takes its side from the letters around a formula, not from those in it")
func formulaLeavesTheSideOfACardAlone() async throws {
    let text = "> $x$ \u{5D0}\u{5D1}\u{5D2}\n>\n> ```\n> a\n> ```"
    let reply = await laidOutReply(text, engine: .core).layout
    #expect(try #require(cards(of: reply).first).frame.minX == 0)
}

@MainActor
@Test("A formula and an image show as such beside a code block in the same list item")
func textBesideACardShowsFormulasAndImages() async throws {
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: true
    )
    document.layout.setImageRenderer(ImageRenderer(BoxRenderer()))
    document.update(
        text: "1. The sum $x+y$ ![Logo](a.png)\n\n   ```\n   a\n   ```",
        isComplete: true
    )
    await document.layout.laidOut()
    let above = try #require(document.layout.allUnits().first?.layout as? CoreBlockLayout)
    #expect(isTypeset(above))
    #expect(!above.text.contains("Logo"))
}

@MainActor
@Test(
    "The rule of a quote runs beside the text and the cards in it without a gap",
    arguments: [
        "> Text\n>\n> ```\n> a\n> ```\n>\n> ```\n> b\n> ```\n>\n> More",
        "> \u{5D0}\u{5D1}\n>\n> ```\n> a\n> ```\n>\n> \u{5D0}\u{5D1}",
        "- > ```\n  > a\n  > ```\n  > Text",
    ],
    TextEngine.allCases
)
func quoteRuleRunsBesideItsCards(text: String, engine: TextEngine) async throws {
    let reply = await laidOutReply(text, engine: engine).layout
    let area = CGRect(x: 0, y: 0, width: reply.width, height: reply.height)
    var rules = reply.backgrounds(in: area).filter { $0.background.cornerRadius == 0 }.map(\.frame)
    let beside = rules.count
    for unit in reply.allUnits() where unit.card == nil {
        rules += unit.layout.rectangles(lines: 0..<unit.layout.lines.count, scale: 3)
            .filter { $0.kind == .rule }
            .map { $0.frame.offsetBy(dx: 0, dy: unit.top) }
    }
    rules.sort { $0.minY < $1.minY }
    try #require(beside == cards(of: reply).count && rules.count > beside)
    for (rule, next) in zip(rules, rules.dropFirst()) {
        #expect(rule.maxY == next.minY)
        #expect(rule.minX == next.minX)
    }
}

@MainActor
@Test(
    "The marker of an item that starts with code sits on the baseline of the card's first line",
    arguments: TextEngine.allCases,
    [true, false]
)
func markerSitsBesideTheFirstLineOfItsCard(engine: TextEngine, showsLanguage: Bool) async throws {
    var style = TextSize.standard.style
    if !showsLanguage {
        style.codeHeader = nil
    }
    let hosted = try await HostedSurface(
        text: "1. ```swift\n   let a = 1\n   ```\n2. Text",
        drawsTextWithMetal: false,
        style: style,
        laysOutTextWithCore: engine.laysOutTextWithCore
    )
    let units = hosted.document.layout.allUnits()
    try #require(units.map(\.isMarker) == [true, false, false])
    let marker = try firstBaseline(of: units[0])
    let card = try #require(hosted.surface.cards.first)
    if showsLanguage {
        let label = try #require(card.subviews.lazy.compactMap { $0 as? UILabel }.first)
        let baseline =
            card.convert(label.frame, to: hosted.surface).midY
            + label.font.ascender - label.font.lineHeight / 2
        #expect(abs(marker - baseline) <= 0.5)
    } else {
        #expect(abs(marker - (try firstBaseline(of: units[1]))) <= 0.5)
    }
    #expect(units[0].layout.frames(of: [0..<2])[0][0].maxX <= card.frame.minX)
}

@MainActor
@Test("The next item keeps its number after a card", arguments: TextEngine.allCases)
func copiedListKeepsItsCode(engine: TextEngine) async throws {
    let reply = await laidOutReply(nestedReplies[0], engine: engine).layout
    #expect(
        try copiedText(of: reply) == """
            Steps

            1.\tOpen the file
            let a = 1
            let b = 2
            and read it.
            2.\tplain
            3.\tDone

            After
            """
    )
    let tasks = await laidOutReply(
        "- [x] a\n  ```\n  b\n  ```\n  c\n- [ ] d",
        engine: engine
    ).layout
    #expect(try copiedText(of: tasks) == "\u{2611}\ta\nb\nc\n\u{2610}\td")
}

@MainActor
@Test(
    "A drag from the text of an item into its card selects the text between them",
    arguments: TextEngine.allCases
)
func selectionReachesIntoTheCard(engine: TextEngine) async throws {
    let reply = await laidOutReply(
        "1. ```\n   first\n   second\n   ```\n2. Open the file\n\n   ```\n   let a = 1\n   ```",
        engine: engine
    ).layout
    let units = reply.allUnits()
    try #require(units.map(\.isMarker) == [true, false, false, false])
    let cards = cards(of: reply)
    let text = units[2]
    let start = try #require(
        reply.closestPosition(to: CGPoint(x: reply.width - 1, y: text.top + 4))
    )
    let end = try #require(
        reply.closestPosition(to: CGPoint(x: reply.width - 1, y: cards[1].frame.maxY - 14))
    )
    #expect(start.unit == text.id)
    #expect(end.unit == units[3].id)
    #expect(reply.text(from: start, to: end).hasSuffix("let a = 1"))
    #expect(!reply.selectionRects(from: start, to: end).isEmpty)

    let whole = reply.selectionRects(
        from: try #require(reply.textStart),
        to: try #require(reply.textEnd)
    )
    #expect(try #require(whole.first).rect.maxX <= cards[0].frame.minX)

    let language = CGPoint(x: cards[0].frame.midX, y: cards[0].frame.minY + 8)
    #expect(try #require(reply.closestPosition(to: language)).unit == units[1].id)
    let gutter = CGPoint(x: 2, y: cards[0].frame.minY + 8)
    #expect(try #require(reply.closestPosition(to: gutter)).unit == units[0].id)
}

private struct ClearRenderer: MarkdownCodeBlockRenderer {
    func drawsBlocks(in language: String?) -> Bool {
        language == "chart"
    }

    func makeBody(code: MarkdownCode) -> some View {
        Color.clear.frame(height: 90)
    }
}

@MainActor
@Test("A renderer draws a code block in a list at the width of its card")
func rendererDrawsNestedBlocks() async throws {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    let text = "1. Text\n\n   ```chart\n   1 2 3\n   ```\n2. More"
    document.update(text: text, isComplete: true)
    await document.layout.laidOut()
    let card = try #require(cards(of: document.layout).first)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(ClearRenderer())]
    await document.layout.laidOut()
    let area = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 2_000)
    let block = try #require(document.layout.customBlocks(in: area).first)
    #expect(block.frame.minX == card.frame.minX)
    #expect(block.frame.width == card.frame.width)
    #expect(document.layout.code(ofBlock: block.id) == "1 2 3")
    document.layout.setHeight(90, ofCustomBlock: block.id)
    #expect(document.layout.customBlocks(in: area).first?.frame.height == 90)
}

@MainActor
@Test("A list whose code a renderer draws copies each number on a line of its own")
func copiedListWithARendererKeepsItsLines() async throws {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(ClearRenderer())]
    document.update(text: "1. ```chart\n   1 2 3\n   ```\n2. More", isComplete: true)
    await document.layout.laidOut()
    let area = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 2_000)
    let block = try #require(document.layout.customBlocks(in: area).first)
    document.layout.setHeight(90, ofCustomBlock: block.id)
    #expect(try copiedText(of: document.layout) == "1.\t\n2.\tMore")
}

@MainActor
@Test("The number beside an empty view of a renderer keeps a line of its own")
func numberBesideAnEmptyViewKeepsItsLine() async throws {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(ClearRenderer())]
    document.update(text: "1. ```chart\n   1 2 3\n   ```\n2. More", isComplete: true)
    await document.layout.laidOut()
    let area = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 2_000)
    let block = try #require(document.layout.customBlocks(in: area).first)
    document.layout.setHeight(0, ofCustomBlock: block.id)
    let units = document.layout.allUnits()
    try #require(units.count == 2)
    #expect(units[1].top >= units[0].top + units[0].layout.height)
    let firstPoint = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 1)
    #expect(document.layout.units(in: firstPoint).map(\.isMarker) == [true])
    #expect(document.layout.customBlocks(in: area).first?.frame.height == 0)
}

@MainActor
@Test("A renderer's view is measured again when a longer number makes its card narrower")
func rendererIsMeasuredForANarrowerCard() async throws {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(ClearRenderer())]
    let text = "98. ```chart\n    1 2 3\n    ```\n99. More\n"
    document.update(text: text, isComplete: false)
    await document.layout.laidOut()
    let area = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 2_000)
    let block = try #require(document.layout.customBlocks(in: area).first)
    document.layout.setHeight(90, ofCustomBlock: block.id)
    try #require(document.layout.customBlocks(in: area).first?.needsHeight == false)
    document.update(text: text + "100. Last", isComplete: false)
    await document.layout.laidOut()
    let narrower = try #require(document.layout.customBlocks(in: area).first)
    try #require(narrower.frame.width < block.frame.width)
    #expect(narrower.needsHeight)
}

@MainActor
@Test("A long list whose items start with code keeps its height when its blocks arrive")
func longListKeepsItsHeightWhenItsCardsArrive() async {
    let jobs = HeldJobs()
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule,
        largeTextLength: 64
    )
    let code = (0..<12).map { "    let value\($0) = \($0)\n" }.joined()
    let text = (10...29).map { "\($0). ```swift\n\(code)    ```\n" }.joined()
    document.update(text: text, isComplete: true)
    let waiting = document.layout.height
    await jobs.held()
    #expect(cards(of: document.layout).count == 20)
    #expect(abs(document.layout.height - waiting) < 0.5)
    jobs.isHolding = false
    jobs.startNext()
    await document.layout.laidOut()
}

@MainActor
@Test("VoiceOver reads the number of an item that starts with code and skips a bullet")
func voiceOverReadsNumbersBesideCards() async throws {
    func labels(of text: String) async -> [String] {
        let document = await laidOutReply(text, engine: .core)
        let surface = MarkdownSurfaceView(
            frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
        )
        surface.reply = document.layout
        surface.layoutIfNeeded()
        return (surface.accessibilityElements ?? []).compactMap {
            ($0 as? UIAccessibilityElement)?.accessibilityLabel
        }
    }
    #expect(
        await labels(of: "1. ```swift\n   a\n   ```\n2. Text")
            == ["1.", "Swift", copyLabel, "a", "2.\tText"]
    )
    #expect(
        await labels(of: "- ```swift\n  a\n  ```\n- Text")
            == ["Swift", copyLabel, "a", "\u{2022}\tText"]
    )
}

/// Colors every `let` in red.
private struct LetHighlighter: MarkdownCodeHighlighter {
    func highlights(for code: MarkdownCode) -> [MarkdownCodeHighlight] {
        code.text.ranges(of: "let").map { MarkdownCodeHighlight(range: $0, color: .red) }
    }
}

@MainActor
@Test("Code blocks in a list get the highlighter's colors as they stream")
func nestedCodeIsColored() async throws {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeHighlighter = CodeHighlighter(LetHighlighter())
    let text = "1. Text\n\n   ```\n   let a = 1\n   ```\n\n   ```\n   let b = 2\n   ```\n"
    for length in 1...text.count {
        document.update(text: String(text.prefix(length)), isComplete: length == text.count)
        await document.layout.laidOut()
    }
    let code = document.layout.allUnits().filter { $0.card != nil }
    #expect(code.map(\.layout.text) == ["let a = 1", "let b = 2"])
    for unit in code {
        let first = try #require(unit.layout.glyphRuns(lines: 0..<1).first)
        #expect(first.color == UIColor(.red))
    }
}
