import CoreGraphics
@testable import RorkMarkdown
import Testing
import UIKit

/// The reply of a document that reads every math delimiter and lays its text out with the core.
@MainActor
private func mathDocument(
    style: LayoutStyle = TextSize.standard.style,
    pause: @escaping ReplyLayout.HighlightPause = { _ in await suspendForever() }
) -> ReplyDocument {
    ReplyDocument(
        width: LayoutSample.width,
        style: style,
        laysOutTextWithCore: true,
        mathDelimiters: .all,
        pause: pause
    )
}

@MainActor
private func units(of document: ReplyDocument) -> [PlacedUnit] {
    let reply = document.layout
    return reply.units(in: CGRect(x: 0, y: -1, width: reply.width, height: reply.height + 2))
}

/// Never returns, as a pause that no test ends.
private func suspendForever() async {
    let (never, continuation) = AsyncStream.makeStream(of: Void.self)
    for await _ in never {}
    continuation.finish()
}

/// Whether a layout draws glyphs of the math font.
func isTypeset(_ layout: CoreBlockLayout) -> Bool {
    layout.glyphRuns(lines: layout.lines.indices).contains {
        $0.font.fontName == "STIXTwoMath-Regular"
    }
}

@MainActor
@Test("A display formula that streams moves only when it closes, and the text above it never moves")
func streamingFormulaMovesOnce() async throws {
    let start = "The roots are \\(r\\) and \\(s\\).\n\n$$\n"
    let formula = "x = \\frac{-b + \\sqrt{b^2 - 4ac}}{2a}\n"
    let reply = start + formula + "$$\n\nMore text."
    let document = mathDocument()
    var above: Set<String> = []
    var edges: [CGFloat] = []
    for length in start.count...reply.count {
        document.update(text: String(reply.prefix(length)), isComplete: length == reply.count)
        await document.layout.laidOut()
        let units = units(of: document)
        let text = try #require(units.first)
        above.insert("\(text.top) \(text.layout.height)")
        if units.count > 1, let edge = units[1].layout.horizontalInkExtent?.lowerBound,
            edges.last != edge
        {
            edges.append(edge)
        }
    }
    #expect(above.count == 1)
    #expect(edges.count == 2)
    #expect(edges[0] < 5)
    let layout = try #require(units(of: document)[1].layout as? CoreBlockLayout)
    let ink = try #require(layout.horizontalInkExtent)
    #expect(abs(ink.lowerBound + ink.upperBound - LayoutSample.width) < 2)
}

@MainActor
@Test("A formula too deep to typeset shows its source until another text takes its place")
func deepFormulaShowsItsSource() async throws {
    let document = mathDocument()
    let deep = "$$" + String(repeating: "{", count: 200) + "x"
    document.update(text: deep, isComplete: false)
    await document.layout.laidOut()
    let open = try #require(units(of: document).first?.layout as? CoreBlockLayout)
    let codeFont = TextSize.standard.style.code.font
    #expect(open.glyphRuns(lines: open.lines.indices).allSatisfy { $0.font == codeFont })
    #expect(open.openFormulasShownAsSource == [0])

    document.update(text: "$$x$$", isComplete: true)
    await document.layout.laidOut()
    let closed = try #require(units(of: document).first?.layout as? CoreBlockLayout)
    #expect(isTypeset(closed))
}

@MainActor
@Test(
    "A paragraph with more than 256 tabs is left to TextKit also when a formula on two source lines divides them",
    arguments: [(100, true), (129, false)]
)
func formulaDoesNotDivideTheTabs(tabsOnEachSide: Int, usesCore: Bool) async throws {
    let tabs = String(repeating: "\t", count: tabsOnEachSide)
    let document = mathDocument()
    document.update(text: "a\(tabs)\\(x\ny\\)\(tabs)b", isComplete: true)
    await document.layout.laidOut()
    let layout = try #require(units(of: document).first?.layout)
    #expect((layout is CoreBlockLayout) == usesCore)
    #expect(layout.formulas.count == (usesCore ? 1 : 0))
}

@Test("A formula that showed its source while it was open keeps it once it closes")
func formulaKeepsTheSourceItShowed() throws {
    let parser = try CoreParser(mathDelimiters: .all)
    var consumer = PatchConsumer()
    let source = "\\(x\\) and \\(y\\)"
    consumer.append(source)
    for case .patch(let bytes) in [try parser.append(source[...]), try parser.finish()] {
        #expect(consumer.receive(bytes).outcome == .applied)
    }
    let block = try #require(consumer.blocks.first)
    let fonts = try CoreFontState()
    let mathGlyphs = try [[], [0], [0, 10]].map { (sourceFormulas: Set<UInt32>) in
        let layout = try #require(
            try CoreBlockLayout(
                block: block,
                source: SourceSpan(Array(source.utf16)),
                style: TextSize.standard.style,
                width: LayoutSample.width,
                fonts: fonts,
                sourceFormulas: sourceFormulas
            )
        )
        return layout.glyphRuns(lines: layout.lines.indices)
            .filter { $0.font.fontName == "STIXTwoMath-Regular" }
            .reduce(0) { $0 + $1.glyphs.count }
    }
    #expect(mathGlyphs == [2, 1, 0])
}

@MainActor
@Test(
    "A formula taller than the screen draws in pieces as it draws whole, each from the glyphs near it",
    arguments: ["Rows ", "\u{5E9}\u{5D5}\u{5E8}\u{5D5}\u{5EA} "],
    [TextSize.standard, TextSize.largest]
)
func tallFormulaDrawsInPieces(before text: String, size: TextSize) async throws {
    let rows = (1...25).map { "\\sqrt{x} &= \\frac{1}{\($0)}" }
    let alignment = "\\begin{aligned}" + rows.joined(separator: " \\\\ ") + "\\end{aligned}"
    let document = mathDocument(style: size.style)
    document.update(text: text + "\\(\\sqrt{\(alignment)}\\)", isComplete: true)
    await document.layout.laidOut()
    let layout = try #require(units(of: document).first?.layout as? CoreBlockLayout)
    try #require(isTypeset(layout))
    try #require(layout.formulaCards.isEmpty)
    try #require(layout.height > 1_000)
    let lines = RangeSet(layout.lines.indices)
    let pieces = stride(from: -InkCanvas.margin, to: layout.height + InkCanvas.margin, by: 128)
        .map { $0..<$0 + 128 }
    func canvas(_ draw: (CGContext) -> Void) -> InkCanvas {
        InkCanvas(width: layout.width, height: layout.height, draw: draw)
    }
    func drawPieces(in context: CGContext, _ draw: (Range<CGFloat>) -> Void) {
        for heights in pieces {
            context.saveGState()
            context.clip(
                to: CGRect(x: -100, y: heights.lowerBound, width: layout.width + 200, height: 128)
            )
            draw(heights)
            context.restoreGState()
        }
    }
    let whole = canvas { layout.draw(lines: layout.lines.indices, in: $0, for: size.traits) }
    let tiles = canvas { context in
        drawPieces(in: context) { _ in
            layout.draw(lines: layout.lines.indices, in: context, for: size.traits)
        }
    }
    #expect(tiles.differingPixels(from: whole) == 0)
    var glyphCount = 0
    let strips = canvas { context in
        drawPieces(in: context) { heights in
            let near = heights.lowerBound - 1..<heights.upperBound + 1
            let runs = layout.glyphRuns(lines: lines, drawingIn: near)
            glyphCount += runs.reduce(0) { $0 + $1.glyphs.count }
            let rectangles = layout.rectangles(
                lines: lines,
                drawingIn: near,
                scale: InkCanvas.scale
            )
            size.traits.performAsCurrent {
                GlyphRenderer.draw(runs, rectangles: rectangles, in: context)
            }
        }
    }
    #expect(strips.differingPixels(from: whole) == 0)
    let allRuns = layout.glyphRuns(lines: layout.lines.indices)
    #expect(glyphCount < 4 * allRuns.reduce(0) { $0 + $1.glyphs.count })
}

@MainActor
@Test("The bar of a radical is level with its sign", arguments: [2, 3])
func radicalBarMeetsItsSign(scale: CGFloat) async throws {
    for size in stride(from: 13, through: 25, by: 0.75) {
        var style = TextSize.standard.style
        style.body.font = .systemFont(ofSize: size)
        let document = mathDocument(style: style)
        document.update(text: "\\(\\sqrt{x}\\)", isComplete: true)
        await document.layout.laidOut()
        let layout = try #require(units(of: document).first?.layout as? CoreBlockLayout)
        let bar = try #require(
            layout.rectangles(lines: layout.lines.indices, scale: scale).first { $0.kind == .rule }
        )
        let canvas = InkCanvas(width: layout.width, height: layout.height, scale: scale) {
            layout.draw(lines: layout.lines.indices, in: $0, for: .standard)
        }
        func middleOfInk(atColumn column: CGFloat) -> CGFloat {
            let column = Int((column + InkCanvas.margin * scale).rounded(.down))
            let first = Int(((bar.frame.minY + InkCanvas.margin) * scale).rounded(.down)) - 2
            let last = Int(((bar.frame.maxY + InkCanvas.margin) * scale).rounded(.up)) + 2
            var sum: CGFloat = 0
            var weighted: CGFloat = 0
            for row in first...last {
                let alpha = CGFloat(canvas.pixels[(row * canvas.pixelWidth + column) * 4 + 3])
                sum += alpha
                weighted += alpha * CGFloat(row)
            }
            return weighted / sum
        }
        let sign = middleOfInk(atColumn: bar.frame.minX * scale - 1)
        let end = middleOfInk(atColumn: bar.frame.maxX * scale - 2)
        #expect(abs(sign - end) < 0.1, "\(size) points")
    }
}

@MainActor
@Test("The space below a block is that of its kind, and a block without one has the common space")
func spaceBelowIsThatOfTheBlock() async throws {
    var style = TextSize.standard.style
    style.blockSpacing = 10
    style.headingSpacing[0] = 21
    style.mathBlockSpacing = 32
    style.headingPadding = []
    style.mathBlockPadding = .zero
    let document = mathDocument(style: style)
    document.update(text: "# A\n\nB\n\n$$x$$\n\nC\n\n## D\n\nE", isComplete: true)
    await document.layout.laidOut()
    let units = units(of: document)
    let gaps = zip(units, units.dropFirst()).map { $1.top - $0.top - $0.layout.height }
    #expect(gaps == [21, 10, 32, 10, 10])
}

@MainActor
@Test("A formula has the color of the text around it unless the style gives formulas a color")
func formulaColorIsThatOfItsTextOrTheStyle() async throws {
    let text = "$x$\n\n$$x$$\n\n> $x$\n>\n> $$x$$\n\n[$x$](https://example.com)"
    func colors(style: LayoutStyle) async -> [UIColor] {
        let document = mathDocument(style: style)
        document.update(text: text, isComplete: true)
        await document.layout.laidOut()
        return units(of: document).flatMap { unit -> [UIColor] in
            guard let layout = unit.layout as? CoreBlockLayout else {
                return []
            }
            return layout.glyphRuns(lines: layout.lines.indices).map(\.color)
        }
    }
    var style = TextSize.standard.style
    let body = style.body.color
    let quote = style.quoteTextColor
    let link = try #require(style.link.color)
    #expect(await colors(style: style) == [body, body, quote, quote, link])

    style.inlineMath.color = .systemIndigo
    style.mathBlock.color = .systemTeal
    #expect(
        await colors(style: style)
            == [.systemIndigo, .systemTeal, .systemIndigo, .systemTeal, .systemIndigo]
    )
}

@MainActor
@Test("A single dollar sign hides the text after it until a pause ends or a formula closes")
func waitingTextShowsAfterThePause() async throws {
    let (ends, end) = AsyncStream.makeStream(of: Void.self)
    var pauses: [Duration] = []
    let document = mathDocument { duration in
        pauses.append(duration)
        for await _ in ends {
            return
        }
    }
    func text() async -> [String] {
        await document.layout.laidOut()
        return units(of: document).map(\.layout.text)
    }
    document.append("The sum $a + b")
    #expect(await text() == ["The sum "])
    document.append(" + c")
    #expect(await text() == ["The sum "])
    #expect(document.isHeightEstimated)

    end.yield()
    for _ in 0..<1_000 where await text() == ["The sum "] {
        await Task.yield()
    }
    #expect(await text() == ["The sum $a + b + c"])
    #expect(!document.isHeightEstimated)
    #expect(pauses == [.milliseconds(400)])
    document.append(" + d")
    #expect(await text() == ["The sum $a + b + c + d"])

    document.append("$")
    #expect(await text() == ["The sum \u{2066}a + b + c + d\u{2069}"])
    let layout = try #require(units(of: document).first?.layout as? CoreBlockLayout)
    #expect(isTypeset(layout))
}

@MainActor
@Test("A display formula that shows its source leaves the others of its quote typeset")
func sourceOfOneFormulaLeavesTheOthersTypeset() async throws {
    let deep = String(repeating: "{", count: 200) + "x" + String(repeating: "}", count: 200)
    let document = mathDocument()
    document.update(text: "> $x$\n>\n> $$\(deep)$$\n>\n> $z$", isComplete: true)
    await document.layout.laidOut()
    let quote = try #require(units(of: document).first?.layout as? CoreBlockLayout)
    let codeFont = TextSize.standard.style.code.font
    let showsSource = quote.lines.indices.map { line in
        quote.glyphRuns(lines: line..<line + 1).contains { $0.font == codeFont }
    }
    #expect(showsSource.first == false)
    #expect(showsSource.last == false)
    #expect(showsSource.contains(true))
}

@MainActor
@Test("A display formula after an open inline formula leaves its quote typeset")
func openInlineFormulaBeforeDisplayFormulaIsTypeset() async throws {
    let document = mathDocument()
    document.update(text: "> $x$ in \\(y\n> $$z", isComplete: false)
    await document.layout.laidOut()
    let quote = try #require(units(of: document).first?.layout as? CoreBlockLayout)
    #expect(isTypeset(quote))
}

@MainActor
@Test("The font of code gives a formula no height")
func codeFontGivesFormulasNoHeight() async throws {
    let text = "A $x$ b\n\n$$x$$"
    var heights: [[CGFloat]] = []
    for size: CGFloat in [10, 80] {
        var style = TextSize.standard.style
        style.code.font = .monospacedSystemFont(ofSize: size, weight: .regular)
        style.codeSpan.font = style.code.font
        let document = mathDocument(style: style)
        document.update(text: text, isComplete: true)
        await document.layout.laidOut()
        heights.append(units(of: document).map(\.layout.height))
    }
    #expect(heights[0] == heights[1])
}

/// Returns the layout of the first unit of a reply.
@MainActor
private func firstLayout(
    of text: String,
    isComplete: Bool = true
) async throws -> CoreBlockLayout {
    let document = mathDocument()
    document.update(text: text, isComplete: isComplete)
    await document.layout.laidOut()
    return try #require(units(of: document).first?.layout as? CoreBlockLayout)
}

@MainActor
@Test(
    "A display formula that starts a list item lies beside the marker, in display style",
    arguments: ["- ", "1. ", "- - ", "- > ", "> 1. "]
)
func displayFormulaStartsAListItem(marker: String) async throws {
    let sum = "\\sum_{k=1}^{n} k = \\frac{n(n+1)}{2}"
    let item = try await firstLayout(of: marker + "$$\(sum)$$")
    let inline = try await firstLayout(of: marker + "$\(sum)$")
    #expect(isTypeset(item))
    #expect(item.lines.count == 1)
    #expect(item.height > inline.height + 10)
    let formula = try #require(item.formulas.first)
    let start = try #require(inline.formulas.first).range.lowerBound
    #expect(formula.range.lowerBound == start)
    #expect(item.caretRect(at: start).minX == inline.caretRect(at: start).minX)
    #expect(formula.source(in: item.text as NSString) == "$$\(sum)$$")

    let source = marker + "$$" + sum + "$$"
    for length in (marker.count + 3)..<source.count {
        let open = try await firstLayout(of: String(source.prefix(length)), isComplete: false)
        #expect(open.caretRect(at: start).minX == item.caretRect(at: start).minX)
        #expect(open.openFormulasShownAsSource.isEmpty)
    }
}

@MainActor
@Test("A display formula too wide for its list item scrolls on the line below the marker")
func wideDisplayFormulaOfAListItemScrolls() async throws {
    let terms = (0..<20).map { "x_{\($0)}" }.joined(separator: " + ")
    let layout = try await firstLayout(of: "- $$\(terms)$$\n- Next")
    #expect(layout.formulas.map(\.showsSource) == [false])
    #expect(layout.lines.count == 2)
    #expect(layout.formulaCards.map(\.line) == [1])
}

@MainActor
@Test("An empty display formula leaves only the marker of its list item")
func emptyDisplayFormulaOfAListItemHoldsNothing() async throws {
    let layout = try await firstLayout(of: "- $$\n  $$\n- Next")
    #expect(layout.formulas.isEmpty)
    #expect(layout.text == "\u{2022}\t")
}

@MainActor
@Test("A large math font leaves the marker of a list item and its line alone")
func displayFormulaLeavesTheMarkerOfItsItemAlone() async throws {
    var style = TextSize.standard.style
    style.mathBlock.font = .systemFont(ofSize: 60)
    let document = mathDocument(style: style)
    let terms = (0..<20).map { "x_{\($0)}" }.joined(separator: " + ")
    document.update(text: "1. Text\n2. $$x$$\n3. $$\(terms)$$", isComplete: true)
    await document.layout.laidOut()
    let items = units(of: document).map(\.layout)
    try #require(items.count == 3)
    let starts = items[..<2].map { item in
        item.caretRect(at: (item.text as NSString).range(of: "\t").location + 1).minX
    }
    #expect(starts[0] == starts[1])
    #expect(items[2].lines.count == 2)
    #expect(items[2].lines[0].bounds.height == items[0].lines[0].bounds.height)
}

@MainActor
@Test(
    "A display formula below a table in the same list item is a paragraph of its own",
    arguments: ["1. ", "- 1. ", "- Text\n\n  "]
)
func formulaBelowANestedTable(start: String) async throws {
    let indent = String(repeating: " ", count: start == "1. " ? 3 : start == "- 1. " ? 5 : 2)
    let formula = "x = 1 \\tag{2}"
    let text =
        start
        + ["| Day |", "| --- |", "| One |", "", "$$\(formula)$$"].joined(separator: "\n" + indent)
    let document = mathDocument()
    document.update(text: text, isComplete: true)
    await document.layout.laidOut()
    let below = try #require(units(of: document).last)
    #expect(below.card == nil && below.layout.text == formula)
    #expect(below.layout.formulas.map(\.showsSource) == [false])
}

@MainActor
@Test("A display formula with a tag that starts a list item shows its source")
func taggedDisplayFormulaOfAListItemShowsItsSource() async throws {
    let source = "$$x = 1 \\tag{2}$$"
    let layout = try await firstLayout(of: "1. \(source)")
    #expect(layout.formulas.map(\.showsSource) == [true])
    #expect(layout.formulas.first?.source(in: layout.text as NSString) == source)
    let marker = try #require(layout.glyphRuns(lines: 0..<1).first)
    #expect(marker.font != TextSize.standard.style.code.font)

    let rows = try await firstLayout(of: "1. $$\n   x = 1\n   + 2 \\tag{2}\n   $$")
    let text = rows.text as NSString
    let starts = ["x", "+"].map { rows.caretRect(at: text.range(of: $0).location) }
    #expect(starts[0].minX == starts[1].minX && starts[0].maxY <= starts[1].minY, "\(starts)")
}
