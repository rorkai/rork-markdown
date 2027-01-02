import RorkMarkdown
import SwiftUI
import Testing
import UIKit

@MainActor
private func makeStorage(
    _ text: String,
    style: LayoutStyle = TextSize.standard.style,
    isComplete: Bool = true
) async -> DocumentStorage {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: style
    )
    document.update(text: text, isComplete: isComplete)
    await document.layout.waitForLayout()
    return document
}

@MainActor
private func cards(of layout: DocumentLayout) -> [PlacedCard] {
    layout.cards(in: CGRect(x: 0, y: -1, width: layout.width, height: layout.height + 2))
}

/// Returns the text that a copy of the whole document holds.
@MainActor
private func copiedText(of layout: DocumentLayout) throws -> String {
    try layout.copy(from: #require(layout.textStart), to: #require(layout.textEnd)).plainText
}

/// Returns the distance from the top of the document to the baseline of a fragment's first line.
@MainActor
private func firstBaseline(of fragment: PlacedFragment) throws -> CGFloat {
    try fragment.top + #require(fragment.layout.lines.first).baseline
}

/// One part of a document as the reader sees it.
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
private func parts(of layout: DocumentLayout) -> [Part] {
    let cards = cards(of: layout)
    return layout.allFragments().map { fragment in
        let card = cards.first { $0.id == fragment.card }
        return Part(
            text: fragment.layout.copiedText(in: 0..<fragment.layout.textLength) ?? "",
            isMarker: fragment.isMarker,
            top: fragment.top,
            height: fragment.layout.height,
            ink: fragment.layout.drawingBounds,
            caretAtEnd: layout.text(of: fragment).caretRect(at: fragment.layout.textLength),
            card: card?.frame,
            language: card?.language
        )
    }
}

private let nestedTexts = [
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
    arguments: nestedTexts
)
func streamedCardsMatchWholeOnes(text: String) async {
    let streamed = await makeStorage("", isComplete: false)
    var end = text.startIndex
    var step = 0
    while end < text.endIndex {
        step += 1
        end = text.index(end, offsetBy: 1 + step % 5, limitedBy: text.endIndex) ?? text.endIndex
        let shown = String(text[..<end])
        streamed.update(text: shown, isComplete: end == text.endIndex)
        await streamed.layout.waitForLayout()
        let whole = await makeStorage(shown, isComplete: end == text.endIndex)
        #expect(parts(of: streamed.layout) == parts(of: whole.layout), "\(shown)")
    }
}

@MainActor
@Test(
    "The card of a code block in a list or a quote starts at the text and ends at the document's edge",
    arguments: [TextSize.standard, .largest]
)
func nestedCardStartsAtTheText(size: TextSize) async throws {
    for text in [
        "1. Text\n\n   ```\n   a\n   ```", "> Text\n>\n> ```\n> a\n> ```",
        "- One\n  - Text\n\n    ```\n    a\n    ```",
    ] {
        let layout = await makeStorage(text, style: size.style).layout
        let card = try #require(cards(of: layout).first)
        let fragments = layout.allFragments()
        let above = try #require(fragments.first)
        let offset = (above.layout.text as NSString).range(of: "Text").location
        let start = layout.text(of: above).caretRect(at: offset).minX
        #expect(abs(card.frame.minX - start) <= 1, "\(text)")
        #expect(card.frame.maxX == layout.width)
        let code = try #require(fragments.last)
        #expect(layout.text(of: code).caretRect(at: 0).minX > card.frame.minX)
    }
}

@MainActor
@Test(
    "A card nested in many lists keeps three fifths of the document's width"
)
func deeplyNestedCardKeepsItsWidth() async throws {
    var text = ""
    for level in 0..<12 {
        text += String(repeating: "  ", count: level) + "- Level\n"
    }
    let indent = String(repeating: "  ", count: 12)
    text += "\n\(indent)```\n\(indent)a\n\(indent)```"
    let layout = await makeStorage(text).layout
    #expect(try #require(cards(of: layout).first).frame.minX == layout.width * 2 / 5)
}

@MainActor
@Test("A right-to-left list mirrors the card inside it")
func rightToLeftListMirrorsTheCard() async throws {
    let leftToRight = await makeStorage("1. Text\n\n   ```\n   a\n   ```").layout
    let rightToLeft = await makeStorage(
        "1. \u{5D0}\u{5D1}\u{5D2}\n\n   ```\n   a\n   ```\n2. ```\n   b\n   ```"
    ).layout
    let frame = try #require(cards(of: leftToRight).first).frame
    let mirrored = try #require(cards(of: rightToLeft).first).frame
    #expect(mirrored.minX == 0)
    #expect(abs(mirrored.maxX - (rightToLeft.width - frame.minX)) <= 1)
    #expect(try #require(cards(of: rightToLeft).first).content.upperBound == mirrored.maxX)
    let marker = try #require(rightToLeft.allFragments().first { $0.isMarker })
    let number = try #require(marker.layout.frames(of: [0..<2]).joined().first)
    #expect(number.minX >= mirrored.maxX)
    #expect(number.maxX <= rightToLeft.width)
}

@MainActor
@Test("A card takes its side from the letters around a formula, not from those in it")
func formulaLeavesTheSideOfACardAlone() async throws {
    let text = "> $x$ \u{5D0}\u{5D1}\u{5D2}\n>\n> ```\n> a\n> ```"
    let layout = await makeStorage(text).layout
    #expect(try #require(cards(of: layout).first).frame.minX == 0)
}

@MainActor
@Test("A formula and an image show as such beside a code block in the same list item")
func textBesideACardShowsFormulasAndImages() async throws {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style
    )
    document.layout.setImageRenderer(ImageRenderer(BoxRenderer()))
    document.update(
        text: "1. The sum $x+y$ ![Logo](a.png)\n\n   ```\n   a\n   ```",
        isComplete: true
    )
    await document.layout.waitForLayout()
    let above = try #require(document.layout.allFragments().first?.layout as? CoreBlockLayout)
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
    ]
)
func quoteRuleRunsBesideItsCards(text: String) async throws {
    let layout = await makeStorage(text).layout
    let area = CGRect(x: 0, y: 0, width: layout.width, height: layout.height)
    var rules = layout.backgrounds(in: area).filter { $0.background.cornerRadius == 0 }.map(\.frame)
    let beside = rules.count
    for fragment in layout.allFragments() where fragment.card == nil {
        rules += fragment.layout.rectangles(lines: 0..<fragment.layout.lines.count, scale: 3)
            .filter { $0.kind == .rule }
            .map { $0.frame.offsetBy(dx: 0, dy: fragment.top) }
    }
    rules.sort { $0.minY < $1.minY }
    try #require(beside == cards(of: layout).count && rules.count > beside)
    for (rule, next) in zip(rules, rules.dropFirst()) {
        #expect(rule.maxY == next.minY)
        #expect(rule.minX == next.minX)
    }
}

@MainActor
@Test(
    "The marker of an item that starts with code sits on the baseline of the card's first line",
    arguments: [true, false]
)
func markerSitsBesideTheFirstLineOfItsCard(showsLanguage: Bool) async throws {
    var style = TextSize.standard.style
    if !showsLanguage {
        style.codeHeader = nil
    }
    let hosted = try await HostedSurface(
        text: "1. ```swift\n   let a = 1\n   ```\n2. Text",
        style: style
    )
    let fragments = hosted.document.layout.allFragments()
    try #require(fragments.map(\.isMarker) == [true, false, false])
    let marker = try firstBaseline(of: fragments[0])
    let card = try #require(hosted.surface.cards.first)
    if showsLanguage {
        let label = try #require(card.subviews.lazy.compactMap { $0 as? UILabel }.first)
        let baseline =
            card.convert(label.frame, to: hosted.surface).midY
            + label.font.ascender - label.font.lineHeight / 2
        #expect(abs(marker - baseline) <= 0.5)
    } else {
        #expect(abs(marker - (try firstBaseline(of: fragments[1]))) <= 0.5)
    }
    #expect(fragments[0].layout.frames(of: [0..<2])[0][0].maxX <= card.frame.minX)
}

@MainActor
@Test("The next item keeps its number after a card")
func copiedListKeepsItsCode() async throws {
    let layout = await makeStorage(nestedTexts[0]).layout
    #expect(
        try copiedText(of: layout) == """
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
    let tasks = await makeStorage(
        "- [x] a\n  ```\n  b\n  ```\n  c\n- [ ] d"
    ).layout
    #expect(try copiedText(of: tasks) == "\u{2611}\ta\nb\nc\n\u{2610}\td")
}

@MainActor
@Test(
    "A drag from the text of an item into its card selects the text between them"
)
func selectionReachesIntoTheCard() async throws {
    let layout = await makeStorage(
        "1. ```\n   first\n   second\n   ```\n2. Open the file\n\n   ```\n   let a = 1\n   ```"
    ).layout
    let fragments = layout.allFragments()
    try #require(fragments.map(\.isMarker) == [true, false, false, false])
    let cards = cards(of: layout)
    let text = fragments[2]
    let start = try #require(
        layout.closestPosition(to: CGPoint(x: layout.width - 1, y: text.top + 4))
    )
    let end = try #require(
        layout.closestPosition(to: CGPoint(x: layout.width - 1, y: cards[1].frame.maxY - 14))
    )
    #expect(start.fragment == text.id)
    #expect(end.fragment == fragments[3].id)
    #expect(layout.text(from: start, to: end).hasSuffix("let a = 1"))
    #expect(!layout.selectionRects(from: start, to: end).isEmpty)

    let whole = layout.selectionRects(
        from: try #require(layout.textStart),
        to: try #require(layout.textEnd)
    )
    #expect(try #require(whole.first).rect.maxX <= cards[0].frame.minX)

    let language = CGPoint(x: cards[0].frame.midX, y: cards[0].frame.minY + 8)
    #expect(try #require(layout.closestPosition(to: language)).fragment == fragments[1].id)
    let gutter = CGPoint(x: 2, y: cards[0].frame.minY + 8)
    #expect(try #require(layout.closestPosition(to: gutter)).fragment == fragments[0].id)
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
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    let text = "1. Text\n\n   ```chart\n   1 2 3\n   ```\n2. More"
    document.update(text: text, isComplete: true)
    await document.layout.waitForLayout()
    let card = try #require(cards(of: document.layout).first)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(ClearRenderer())]
    await document.layout.waitForLayout()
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
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(ClearRenderer())]
    document.update(text: "1. ```chart\n   1 2 3\n   ```\n2. More", isComplete: true)
    await document.layout.waitForLayout()
    let area = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 2_000)
    let block = try #require(document.layout.customBlocks(in: area).first)
    document.layout.setHeight(90, ofCustomBlock: block.id)
    #expect(try copiedText(of: document.layout) == "1.\t\n2.\tMore")
}

@MainActor
@Test("The number beside an empty view of a renderer keeps a line of its own")
func numberBesideAnEmptyViewKeepsItsLine() async throws {
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(ClearRenderer())]
    document.update(text: "1. ```chart\n   1 2 3\n   ```\n2. More", isComplete: true)
    await document.layout.waitForLayout()
    let area = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 2_000)
    let block = try #require(document.layout.customBlocks(in: area).first)
    document.layout.setHeight(0, ofCustomBlock: block.id)
    let fragments = document.layout.allFragments()
    try #require(fragments.count == 2)
    #expect(fragments[1].top >= fragments[0].top + fragments[0].layout.height)
    let firstPoint = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 1)
    #expect(document.layout.fragments(in: firstPoint).map(\.isMarker) == [true])
    #expect(document.layout.customBlocks(in: area).first?.frame.height == 0)
}

@MainActor
@Test("A renderer's view is measured again when a longer number makes its card narrower")
func rendererIsMeasuredForANarrowerCard() async throws {
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeBlockRenderers = [CodeBlockRenderer(ClearRenderer())]
    let text = "98. ```chart\n    1 2 3\n    ```\n99. More\n"
    document.update(text: text, isComplete: false)
    await document.layout.waitForLayout()
    let area = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 2_000)
    let block = try #require(document.layout.customBlocks(in: area).first)
    document.layout.setHeight(90, ofCustomBlock: block.id)
    try #require(document.layout.customBlocks(in: area).first?.needsHeight == false)
    document.update(text: text + "100. Last", isComplete: false)
    await document.layout.waitForLayout()
    let narrower = try #require(document.layout.customBlocks(in: area).first)
    try #require(narrower.frame.width < block.frame.width)
    #expect(narrower.needsHeight)
}

@MainActor
@Test("A long list whose items start with code keeps its height when its blocks arrive")
func longListKeepsItsHeightWhenItsCardsArrive() async {
    let jobs = HeldJobs()
    let document = DocumentStorage(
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
    await document.layout.waitForLayout()
}

@MainActor
@Test("VoiceOver reads the number of an item that starts with code and skips a bullet")
func voiceOverReadsNumbersBesideCards() async throws {
    func labels(of text: String) async -> [String] {
        let document = await makeStorage(text)
        let surface = MarkdownSurfaceView(
            frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
        )
        surface.layout = document.layout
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
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.layout.codeHighlighter = CodeHighlighter(LetHighlighter())
    let text = "1. Text\n\n   ```\n   let a = 1\n   ```\n\n   ```\n   let b = 2\n   ```\n"
    for length in 1...text.count {
        document.update(text: String(text.prefix(length)), isComplete: length == text.count)
        await document.layout.waitForLayout()
    }
    let code = document.layout.allFragments().filter { $0.card != nil }
    #expect(code.map(\.layout.text) == ["let a = 1", "let b = 2"])
    for fragment in code {
        let first = try #require(fragment.layout.glyphRuns(lines: 0..<1).first)
        #expect(first.color == UIColor(.red))
    }
}
