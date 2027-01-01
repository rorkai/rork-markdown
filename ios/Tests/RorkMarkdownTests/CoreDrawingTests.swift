import Foundation
import Testing
import UIKit

@testable import RorkMarkdown

/// A block that ``TextKitLayout`` and ``CoreBlockLayout`` break and stack into the same lines.
struct MatchedBlock {
    let name: String
    let textKit: TextKitLayout
    let core: CoreBlockLayout

    /// The document of the core that holds ``core``, and its fragment there.
    let place: (document: CoreDocumentLayout, fragment: PlacedFragment)
}

/// Returns the blocks of samples whose lines both layouts break and stack alike.
///
/// A block with a vertical tab never matches, because the tab is as wide as a space in the core and
/// has no width in TextKit 2.
///
/// - Returns: The matched blocks, and how many blocks did not match.
func matchedBlocks(
    _ samples: [LayoutSample],
    style: LayoutStyle,
    fonts: CoreFontState
) throws -> (matched: [MatchedBlock], unmatched: Int) {
    var matched: [MatchedBlock] = []
    var unmatched = 0
    for sample in samples {
        let (document, fragments) = try sample.document.laidOut(
            style: style,
            width: LayoutSample.width,
            fonts: fonts
        )
        for (index, (element, fragment)) in zip(sample.document.elements, fragments).enumerated() {
            guard let core = fragment.layout as? CoreBlockLayout else {
                throw RefusedText()
            }
            let textKit = try TextKitLayout(
                element: element,
                style: style,
                width: LayoutSample.width
            )
            guard !core.text.contains("\u{0B}"), linesMatch(core, textKit) else {
                unmatched += 1
                continue
            }
            matched.append(
                MatchedBlock(
                    name: "\(sample.name) block \(index)",
                    textKit: textKit,
                    core: core,
                    place: (document, fragment)
                )
            )
        }
    }
    return (matched, unmatched)
}

private func linesMatch(_ core: CoreBlockLayout, _ textKit: TextKitLayout) -> Bool {
    guard core.lines.count == textKit.lines.count, abs(core.height - textKit.height) <= 0.01
    else {
        return false
    }
    return zip(core.lines, textKit.lines).allSatisfy { line, textKitLine in
        abs(line.bounds.minY - textKitLine.bounds.minY) <= 0.01
            && abs(line.bounds.maxY - textKitLine.bounds.maxY) <= 0.01
            && abs(line.baseline - textKitLine.baseline) <= 0.01
            && core.textRange(onLinesIn: line.baseline..<(line.baseline + 0.01))
                == textKit.textRange(onLinesIn: line.baseline..<(line.baseline + 0.01))
    }
}

/// Returns how many pixels of the core's drawing of a block differ by more than 2 levels in a
/// channel from TextKit 2's drawing.
private func pixelsDifferingFromTextKit(_ block: MatchedBlock, size: TextSize) -> Int {
    let expected = InkCanvas(block.textKit, traits: size.traits)
    let drawn = InkCanvas(block.core, traits: size.traits)
    return stride(from: 0, to: drawn.pixels.count, by: 4).count { start in
        (start..<start + 4).contains {
            abs(Int(drawn.pixels[$0]) - Int(expected.pixels[$0])) > 2
        }
    }
}

/// The most pixels in which the drawings of a block with Thai text may differ.
///
/// The core puts a tone mark or a vowel sign of the bold heading up to 0.6 points to the right of
/// where TextKit 2 puts it. The Thai system font is one variable font for every weight, and it moves
/// the anchors of its marks as the letters get bolder. The core follows the font, so a mark ends at
/// the right edge of its letter in bold as it does in regular. Core Text keeps the regular anchors
/// at every weight, so the same mark ends too far left in bold.
///
/// In the paragraph, a letter lies 0.002 points from TextKit 2's place and so rounds to the next
/// quarter of a pixel. Both were measured on the iOS 27.2 simulator (2026-12-25).
private let differingThaiPixels = [
    "thai heading block 0": 900, "words without spaces block 0": 200,
]

/// The core's drawing of each block whose lines match TextKit 2's matches TextKit 2's drawing.
///
/// The comparison runs at the standard text size only. At sizes that fall between those of the
/// system font's `trak` table, such as 25 and 53 points, the core tracks each glyph half a font
/// unit wider than Core Text, so the glyphs move apart by up to 0.01 points each (iOS 27.2
/// simulator, 2026-12-20).
///
/// It also runs at 2x only. In the bold Arabic heading, the core puts glyphs up to 0.004 points
/// from where Core Text puts them, which moves some of them to other subpixel positions at 3x
/// (iOS 27.2 simulator, 2026-12-20).
@Test("The core draws each block whose lines match TextKit 2's as TextKit 2 draws it")
func coreDrawsBlocksLikeTextKit() throws {
    let size = TextSize.standard
    let (matched, _) = try matchedBlocks(
        LayoutSamples.all() + drawingSamples,
        style: size.style,
        fonts: CoreFontState()
    )
    var checked = 0
    var backgrounds = 0
    var rules = 0
    for block in matched {
        let core = block.core
        let rectangles = core.rectangles(lines: core.lines.indices, scale: InkCanvas.scale)
        backgrounds += rectangles.count { $0.kind == .background }
        rules += rectangles.count { $0.kind == .rule }
        let different = pixelsDifferingFromTextKit(block, size: size)
        let limit = differingThaiPixels[block.name, default: 0]
        #expect(different <= limit, "\(block.name): \(different) pixels differ")
        checked += 1
    }
    #expect(checked > 90)
    #expect(backgrounds > 0)
    #expect(rules > 0)
}

@Test(
    "The core keeps each line's ink between the top and the bottom it gives for the line and inside its drawing bounds, and draws a block line by line and column by column as it draws it whole",
    arguments: TextSize.allCases
)
func coreLinesHoldTheirInk(size: TextSize) throws {
    let fonts = try CoreFontState()
    let pixel = 1 / InkCanvas.scale
    var inkAboveBox = 0
    var outside: [String] = []
    for sample in try LayoutSamples.all() + drawingSamples {
        let layouts = try CoreBlockLayout.layouts(
            of: sample.document,
            style: size.style,
            width: LayoutSample.width,
            fonts: fonts
        )
        for (blockIndex, layout) in layouts.enumerated() {
            let name = "\(sample.name) block \(blockIndex)"
            if size == .standard {
                let whole = InkCanvas(width: layout.contentWidth, height: layout.height) {
                    context in
                    layout.draw(lines: layout.lines.indices, in: context, for: size.traits)
                }
                let lineByLine = InkCanvas(width: layout.contentWidth, height: layout.height) {
                    context in
                    for index in layout.lines.indices {
                        layout.draw(lines: index..<(index + 1), in: context, for: size.traits)
                    }
                }
                #expect(whole.differingPixels(from: lineByLine) == 0, "\(name)")
                let columnByColumn = InkCanvas(width: layout.contentWidth, height: layout.height) {
                    context in
                    let area = context.boundingBoxOfClipPath
                    for left in stride(from: area.minX, to: area.maxX, by: 100) {
                        context.saveGState()
                        context.clip(
                            to: CGRect(x: left, y: area.minY, width: 100, height: area.height)
                        )
                        layout.draw(lines: layout.lines.indices, in: context, for: size.traits)
                        context.restoreGState()
                    }
                }
                #expect(whole.differingPixels(from: columnByColumn) == 0, "\(name)")
            }
            for index in layout.lines.indices {
                let lines = index..<(index + 1)
                let top = layout.top(ofLines: lines)
                let bottom = layout.bottom(ofLines: lines)
                guard let ink = lineInk(index, of: layout, size: size) else {
                    continue
                }
                if ink.minY < layout.lines[index].bounds.minY {
                    inkAboveBox += 1
                }
                if !layout.drawingBounds.insetBy(dx: -pixel, dy: -pixel).contains(ink) {
                    outside.append("\(name) line \(index) draws \(ink) outside the drawing bounds")
                }
                if ink.minY < top - pixel || ink.maxY > bottom + pixel {
                    outside.append(
                        "\(name) line \(index) has ink from \(ink.minY) to \(ink.maxY) between "
                            + "\(top) and \(bottom)"
                    )
                }
            }
        }
    }
    #expect(outside.isEmpty, "\(outside)")
    #expect(inkAboveBox > 0)
}

/// Returns the rectangle in a block's points that holds the ink of one of its lines, or `nil` when
/// the line has none.
private func lineInk(_ index: Int, of layout: CoreBlockLayout, size: TextSize) -> CGRect? {
    let lines = index..<(index + 1)
    let top = layout.top(ofLines: lines)
    let height = layout.bottom(ofLines: lines) - top
    let canvas = InkCanvas(width: layout.contentWidth, height: height) { context in
        context.translateBy(x: 0, y: -top)
        layout.draw(lines: lines, in: context, for: size.traits)
    }
    return canvas.inkBounds?.offsetBy(dx: 0, dy: top)
}

/// No line of a block draws into the lines above it, also where they belong to two fragments.
///
/// The rule of a quote runs on from line to line, so it is left out here.
@Test(
    "The core keeps the ink of each line below the ink of the lines above",
    arguments: TextSize.allCases
)
func coreLinesKeepTheirInkApart(size: TextSize) throws {
    let fonts = try CoreFontState()
    var style = size.style
    style.quoteRuleColor = .clear
    let pixel = 1 / InkCanvas.scale
    var overlaps: [String] = []
    for sample in try LayoutSamples.all() + drawingSamples {
        let fragments = try sample.document.fragments(
            style: style,
            width: LayoutSample.width,
            fonts: fonts
        )
        var inkBottom = -CGFloat.infinity
        for (fragmentIndex, fragment) in fragments.enumerated() {
            let layout = try #require(fragment.layout as? CoreBlockLayout)
            if fragment.id.index == 0 {
                inkBottom = -.infinity
            }
            for index in layout.lines.indices {
                guard let ink = lineInk(index, of: layout, size: size) else {
                    continue
                }
                if fragment.top + ink.minY < inkBottom - pixel {
                    overlaps.append(
                        "\(sample.name) element \(fragmentIndex) line \(index) has ink from "
                            + "\(fragment.top + ink.minY), and the lines above have ink down to "
                            + "\(inkBottom)"
                    )
                }
                inkBottom = max(inkBottom, fragment.top + ink.maxY)
            }
        }
    }
    #expect(overlaps.isEmpty, "\(overlaps)")
}

/// Returns the core's layout of the first block of a document at the width of the samples.
func coreLayout(
    of document: TestDocument,
    style: LayoutStyle = TextSize.standard.style,
    fonts: CoreFontState
) throws -> CoreBlockLayout {
    try CoreBlockLayout.layout(
        of: document,
        style: style,
        width: LayoutSample.width,
        fonts: fonts
    )
}

@Test(
    "The core measures the ink of a glyph where Core Text draws it, within two font units",
    arguments: ["汉", "，", "か", "g", "😀"],
    [10, 17, 53] as [CGFloat]
)
func coreMeasuresGlyphInk(text: String, size: CGFloat) throws {
    var style = TextSize.standard.style
    style.body.font = .systemFont(ofSize: size)
    let layout = try coreLayout(
        of: TestDocument([.paragraph([.text(text)])]),
        style: style,
        fonts: CoreFontState()
    )
    let run = try #require(layout.glyphRuns(lines: 0..<1).first)
    let glyph = try #require(run.glyphs.first)
    let font = run.font as CTFont
    let bounds =
        CTFontCreatePathForGlyph(font, glyph, nil)?.boundingBoxOfPath
        ?? CTFontGetBoundingRectsForGlyphs(font, .default, [glyph], nil, 1)
    let tolerance = size / 400
    #expect(abs(layout.widestGlyphInk - bounds.width) < tolerance)
    let extent = try #require(layout.horizontalInkExtent)
    let left = run.positions[0].x + bounds.minX - 2
    let right = run.positions[0].x + bounds.maxX + 2
    #expect((-tolerance..<1).contains(left - extent.lowerBound))
    #expect((-tolerance..<1).contains(extent.upperBound - right))
}

@Test(
    "The core draws strikethroughs, underlines, task boxes and bullets as TextKit 2 draws them, where its lines match TextKit 2's"
)
func coreDrawsDecorationsLikeTextKit() throws {
    let size = TextSize.standard
    var style = size.style
    style.link.isUnderlined = true
    let samples =
        try LayoutSamples.all().filter { $0.name == "task list" } + listMarkerSamples
        + textDecorationSamples
    let (matched, _) = try matchedBlocks(samples, style: style, fonts: CoreFontState())
    var checked = 0
    var kinds: [TextRectangle.Kind] = []
    for block in matched {
        let core = block.core
        kinds += core.rectangles(lines: core.lines.indices, scale: InkCanvas.scale).map(\.kind)
        let different = pixelsDifferingFromTextKit(block, size: size)
        #expect(different == 0, "\(block.name): \(different) pixels differ")
        checked += 1
    }
    #expect(checked >= 6)
    #expect(kinds.contains(.strikethrough))
    #expect(kinds.contains(.underline))
    #expect(kinds.contains(.checkMark))
    #expect(
        kinds.contains {
            if case .uncheckedTaskBox = $0 { true } else { false }
        }
    )
    #expect(Bullet.allCases.allSatisfy { kinds.contains(.bullet($0)) })
}

@Test(
    "The core draws an underlined link in Arabic and in Latin letters as TextKit 2 draws it, at the standard and the largest text size",
    arguments: ["مرحبا بالعالم", "Hello, world"],
    [TextSize.standard, .largest]
)
func coreUnderlinesLinksLikeTextKit(text: String, size: TextSize) throws {
    var style = size.style
    style.link.isUnderlined = true
    let sample = LayoutSample(
        name: "underlined link",
        document: TestDocument([.paragraph([.link("https://example.com", [.text(text)])])])
    )
    let (matched, _) = try matchedBlocks([sample], style: style, fonts: CoreFontState())
    let block = try #require(matched.first)
    let rectangles = block.core.rectangles(lines: block.core.lines.indices, scale: InkCanvas.scale)
    #expect(rectangles.contains { $0.kind == .underline })
    #expect(pixelsDifferingFromTextKit(block, size: size) == 0)
}

@Test(
    "The core strikes text through at one height where other fonts draw some of its letters, as TextKit 2 does",
    arguments: ["القطار الليلي بعد اليوم", "Train القطار 列车 to Cairo 🚆"],
    [TextSize.standard, .largest]
)
func coreStrikesFallbackFontsLikeTextKit(text: String, size: TextSize) throws {
    let sample = LayoutSample(
        name: "struck text",
        document: TestDocument([.paragraph([.strikethrough([.text(text)])])])
    )
    let (matched, _) = try matchedBlocks([sample], style: size.style, fonts: CoreFontState())
    let block = try #require(matched.first)
    let lines = block.core.lines
    let rectangles = block.core.rectangles(lines: lines.indices, scale: InkCanvas.scale)
    #expect(rectangles.count { $0.kind == .strikethrough } == lines.count)
    #expect(pixelsDifferingFromTextKit(block, size: size) == 0)
}

@Test("The core sizes the background of code by the fonts that draw it, as TextKit 2 does")
func coreSizesFallbackBackgroundsLikeTextKit() throws {
    let size = TextSize.standard
    let fonts = try CoreFontState()
    let fallbacks = ["\u{0F42}", "\u{D55C}", "\u{1200}", "\u{10380}"].flatMap { code in
        [
            LayoutSample(name: "code \(code)", document: TestDocument([.paragraph([.code(code)])])),
            LayoutSample(
                name: "heading code \(code)",
                document: TestDocument([.heading(1, [.code(code)])])
            ),
        ]
    }
    var tall = size.style
    tall.codeSpan.font = UIFont(name: "Zapfino", size: 24)
    let emoji = [
        LayoutSample(
            name: "emoji in tall code",
            document: TestDocument([.paragraph([.text("a "), .code("\u{2764}\u{FE0F}")])])
        )
    ]
    let (fallbackBlocks, fallbacksUnmatched) = try matchedBlocks(
        fallbacks,
        style: size.style,
        fonts: fonts
    )
    let (emojiBlocks, emojiUnmatched) = try matchedBlocks(emoji, style: tall, fonts: fonts)
    #expect(fallbacksUnmatched == 0 && emojiUnmatched == 0)
    for block in fallbackBlocks + emojiBlocks {
        let different = pixelsDifferingFromTextKit(block, size: size)
        #expect(different == 0, "\(block.name): \(different) pixels differ")
        let core = block.core
        for index in core.lines.indices {
            let lines = index..<(index + 1)
            for rectangle in core.rectangles(lines: lines, scale: InkCanvas.scale)
            where rectangle.kind == .background {
                #expect(rectangle.frame.minY >= core.top(ofLines: lines))
                #expect(rectangle.frame.maxY <= core.bottom(ofLines: lines))
            }
        }
    }
}

@Test("Whitespace at the end of a code line widens the content and the selection as in TextKit 2")
func coreCodeContentHoldsTrailingWhitespace() throws {
    let style = TextSize.standard.style
    let fonts = try CoreFontState()
    for (space, count) in [("\u{20}", 60), ("\u{1680}", 60), ("\u{3000}", 60), ("\u{20}", 12_000)] {
        let document = TestDocument([
            .code(info: "", lines: ["x" + String(repeating: space, count: count)])
        ])
        let textKit = try TextKitLayout(
            element: document.elements[0],
            style: style,
            width: LayoutSample.width
        )
        let core = try coreLayout(of: document, fonts: fonts)
        #expect(core.contentWidth == textKit.contentWidth, "\(count) \(space.unicodeScalars)")
        let all = 0..<core.textLength
        let coreEnd = core.selectionRects(in: all).map(\.rect.maxX).max() ?? 0
        let textKitEnd = textKit.selectionRects(in: all).map(\.rect.maxX).max() ?? 0
        #expect(abs(coreEnd - textKitEnd) < 0.5, "\(count) \(space.unicodeScalars)")
    }
}

@Test(
    "Vertical box characters meet from line to line beside accents and Chinese",
    arguments: TextSize.allCases
)
func boxCharactersMeetDownTheLines(size: TextSize) throws {
    let lines = [
        "\u{2502} a", "\u{2502} 中文", "\u{251C}\u{2500}\u{2500} garçon", "\u{2502}",
        "\u{2502} École", "\u{2502} b",
    ]
    let layout = try coreLayout(
        of: TestDocument([.code(info: "", lines: lines)]),
        style: size.style,
        fonts: CoreFontState()
    )
    try #require(layout.lines.count == lines.count)
    #expect(gaps(in: layout, for: size) == [])
}

/// Returns the rows of pixels between the middle of the first line and the middle of the last that
/// have no ink where the first character stands.
private func gaps(in layout: CoreBlockLayout, for size: TextSize) -> [Int] {
    let canvas = InkCanvas(
        width: LayoutSample.width,
        height: layout.height,
        scale: 3
    ) { context in
        layout.draw(lines: layout.lines.indices, in: context, for: size.traits)
    }
    let character = layout.selectionRects(in: 0..<1)[0].rect
    let column = Int((character.midX + InkCanvas.margin) * canvas.scale)
    let middles = layout.lines.map { Int(($0.bounds.midY + InkCanvas.margin) * canvas.scale) }
    return (middles[0]...middles[middles.count - 1]).filter { row in
        let start = (row * canvas.pixelWidth + column) * 4 + 3
        let alphas = [canvas.pixels[start - 4], canvas.pixels[start], canvas.pixels[start + 4]]
        return alphas.allSatisfy { $0 < InkCanvas.inkAlpha }
    }
}

@Test(
    "A quote rule draws its end in the tile of its last line when that line's box reaches below the next line's top",
    arguments: [TextSize.standard.style.body.font.pointSize, 48]
)
func coreQuoteRuleEndsInItsTile(pointSize: CGFloat) throws {
    var style = TextSize.standard.style
    style.body.font = .systemFont(ofSize: pointSize)
    let layout = try coreLayout(
        of: TestDocument([.quote([.paragraph([.text("a")]), .paragraph([.text("\u{2028}")])])]),
        style: style,
        fonts: CoreFontState()
    )
    let whole = InkCanvas(width: layout.width, height: layout.height) { context in
        layout.draw(lines: layout.lines.indices, in: context, for: .standard)
    }
    let lineByLine = InkCanvas(width: layout.width, height: layout.height) { context in
        for index in layout.lines.indices {
            layout.draw(lines: index..<(index + 1), in: context, for: .standard)
        }
    }
    #expect(whole.differingPixels(from: lineByLine) == 0)
    for index in layout.lines.indices {
        let lines = index..<(index + 1)
        let top = layout.top(ofLines: lines)
        let bottom = layout.bottom(ofLines: lines)
        let canvas = InkCanvas(width: layout.width, height: bottom - top) { context in
            context.translateBy(x: 0, y: -top)
            layout.draw(lines: lines, in: context, for: .standard)
        }
        if let ink = canvas.inkBounds?.offsetBy(dx: 0, dy: top) {
            #expect(ink.maxY <= bottom + 1 / InkCanvas.scale)
        }
    }
}

@MainActor
@Test("A caret lies on the line that holds its offset when tall marks reach above a blank line")
func coreCaretStaysOnItsLine() throws {
    let marked = "A" + String(repeating: "\u{0301}", count: 10)
    let document = TestDocument([.paragraph([.text("a\u{2028}\u{2028}" + marked)])])
    let text = try document.texts(fonts: CoreFontState())[0]
    let layout = text.layout
    try #require(layout.lines.count == 3)
    try #require(layout.heights(ofLine: 2).lowerBound < layout.lines[1].bounds.maxY)
    #expect(text.caretRect(at: 3).minY == layout.heights(ofLine: 2).lowerBound)
    #expect(text.caretRect(at: 2).minY == layout.heights(ofLine: 1).lowerBound)
}

@MainActor
@Test("A move by lines keeps its offset on a line whose sinking marks cover the blank line below")
func coreLineMoveStaysBesideCoveredBlankLine() throws {
    let marked = "ag" + String(repeating: "\u{0316}", count: 8)
    let document = TestDocument([.paragraph([.text("ab\u{2028}\(marked)\u{2028}\u{2028}ab")])])
    let text = try document.texts(fonts: CoreFontState())[0]
    try #require(text.layout.lines.count == 4)
    let caret = text.caretRect(at: 4)
    try #require(caret.midY >= text.layout.heights(ofLine: 2).lowerBound)
    #expect(text.offset(belowLineOf: 1) == 4)
}

@Test("A character of the core is a grapheme cluster that the core keeps whole")
func coreCharactersAreItsClusters() throws {
    let layout = try coreLayout(
        of: TestDocument([.paragraph([.text("\u{1B13}\u{1B44}\u{1B31} a")])]),
        fonts: CoreFontState()
    )
    #expect(layout.characterRange(containing: 0) == 0..<3)
    #expect(layout.characterRange(containing: 2) == 0..<3)
    #expect(layout.characterRange(containing: 3) == 3..<4)
    let rects = layout.selectionRects(in: layout.characterRange(containing: 0))
    #expect(rects.contains { $0.rect.width > 0 })
}

@MainActor
@Test(
    "A hit test on the first line finds its start after a lone line separator",
    arguments: [TextSize.standard.style.body.font.pointSize, 48]
)
func coreHitTestStaysOnItsLine(pointSize: CGFloat) throws {
    var style = TextSize.standard.style
    style.body.font = .systemFont(ofSize: pointSize)
    let document = TestDocument([.paragraph([.text("\u{2028}")])])
    let text = try document.texts(style: style, fonts: CoreFontState())[0]
    #expect(text.offset(closestTo: .zero) == 0)
}

@Test("A selection of text in both directions starts with the rectangle that holds its start")
func coreSelectionEndsHoldItsEnds() throws {
    let layout = try coreLayout(
        of: TestDocument([.paragraph([.text("\u{05D0}\u{05D1} 12 \u{05D2}\u{05D3}")])]),
        fonts: CoreFontState()
    )
    let rects = layout.selectionRects(in: 0..<layout.textLength).map(\.rect)
    let banded = layout.selectionRects(in: 0..<layout.textLength, onLinesIn: 0..<layout.height)
    try #require(rects.count > 1)
    #expect(rects.first?.maxX == rects.map(\.maxX).max())
    #expect(rects.last?.minX == rects.map(\.minX).min())
    #expect(banded.map(\.rect) == rects)
}

/// Returns the stretches of a line that rectangles cover, with stretches that touch merged.
private func spans(of frames: [CGRect]) -> [ClosedRange<CGFloat>] {
    frames.sorted { $0.minX < $1.minX }.reduce(into: []) { spans, frame in
        if let last = spans.last, frame.minX <= last.upperBound + 0.01 {
            spans[spans.count - 1] = last.lowerBound...max(last.upperBound, frame.maxX)
        } else {
            spans.append(frame.minX...frame.maxX)
        }
    }
}

/// Checks that the decorations of one kind in a layout of one line cover what a selection of a range
/// covers, and that no two of them overlap by more than a distance in points.
///
/// A decoration's width rounds up to whole points, so its end can lie less than a point too far.
private func expectDecorations(
    _ kind: TextRectangle.Kind,
    in layout: CoreBlockLayout,
    toCover range: Range<Int>,
    overlap: CGFloat = 0
) throws {
    let frames = layout.rectangles(lines: layout.lines.indices, scale: 2)
        .filter { $0.kind == kind }.map(\.frame)
    try #require(!frames.isEmpty)
    for (index, frame) in frames.enumerated() {
        for other in frames[(index + 1)...] {
            let width = frame.intersection(other).width
            #expect(width <= overlap, "\(kind): \(frame) and \(other)")
        }
    }
    let covered = spans(of: frames)
    let selected = spans(of: layout.selectionRects(in: range).map(\.rect))
    #expect(covered.count == selected.count, "\(kind): \(covered), selected \(selected)")
    for (span, expected) in zip(covered, selected) {
        #expect(abs(span.lowerBound - expected.lowerBound) < 0.01, "\(kind): \(covered)")
        #expect((-0.01..<1).contains(span.upperBound - expected.upperBound), "\(kind): \(covered)")
    }
}

/// A paragraph with a strikethrough and a link beside or inside Arabic ligatures of a lam and an
/// alef.
private struct LigatureSample {
    /// The plain, the struck, the plain, the linked and the plain text of the paragraph.
    let parts: [String]

    /// How many letters at the start of the struck and of the linked text end a ligature that starts
    /// before it.
    var lettersOfEarlierLigature = 0

    /// How many letters after the struck and after the linked text end a ligature that starts in it.
    var lettersAfter = 0
}

@Test(
    "A strikethrough and an underline cover the whole of a ligature whose first letter has them, and nothing of any other ligature",
    arguments: [
        LigatureSample(parts: ["", "لا", " و", "لا", "."]),
        LigatureSample(parts: ["ل", "أحمد", " ل", "أن", ""], lettersOfEarlierLigature: 1),
        LigatureSample(parts: ["", "أن ل", "إذا ", "أن ل", "أن"], lettersAfter: 1),
    ]
)
private func decorationsCoverWholeLigatures(sample: LigatureSample) throws {
    var style = TextSize.standard.style
    style.link.isUnderlined = true
    let parts = sample.parts
    let document = TestDocument([
        .paragraph([
            .text(parts[0]), .strikethrough([.text(parts[1])]), .text(parts[2]),
            .link("https://example.com", [.text(parts[3])]), .text(parts[4]),
        ])
    ])
    let layout = try coreLayout(of: document, style: style, fonts: CoreFontState())
    func covered(_ part: Int) -> Range<Int> {
        let start = parts[..<part].joined().utf16.count
        let end = start + parts[part].utf16.count
        return start + sample.lettersOfEarlierLigature..<end + sample.lettersAfter
    }
    try expectDecorations(.strikethrough, in: layout, toCover: covered(1), overlap: 1)
    try expectDecorations(.underline, in: layout, toCover: covered(3), overlap: 1)
    let (blocks, _) = try matchedBlocks(
        [LayoutSample(name: "ligatures", document: document)],
        style: TextSize.standard.style,
        fonts: CoreFontState()
    )
    #expect(try pixelsDifferingFromTextKit(#require(blocks.first), size: .standard) == 0)
}

@Test(
    "The core strikes through and underlines each grapheme cluster that spans two runs once",
    arguments: [
        "\u{26A0}\u{FE0F}\u{200C}", "\u{26A0}\u{FE0F}\u{200C}\u{1F1EE}",
        "\u{1F600}\u{26A0}\u{FE0F}\u{200C}",
    ]
)
func coreDecoratesAClusterAcrossRunsOnce(text: String) throws {
    var style = TextSize.standard.style
    style.link.isUnderlined = true
    let document = TestDocument([
        .paragraph([
            .text("Watch "), .link("https://example.com", [.text(text)]), .text(" and "),
            .strikethrough([.text(text)]), .text(" out"),
        ])
    ])
    let layout = try coreLayout(of: document, style: style, fonts: CoreFontState())
    let start = "Watch \(text) and ".utf16.count
    try expectDecorations(
        .strikethrough,
        in: layout,
        toCover: start..<start + text.utf16.count
    )
    try expectDecorations(.underline, in: layout, toCover: #require(layout.links.first).range)
}

/// A known cause of differences between the geometry of ``CoreBlockLayout`` and of
/// ``TextKitLayout`` in a block whose lines match, which the comparison accepts until a change
/// removes it.
///
/// The causes come from runs on the iOS 26.5 and 27.2 simulators from 2026-12-20 to 2026-12-25.
private enum KnownGeometryDifference: String, CaseIterable {
    /// TextKit 2 puts the edge between two glyphs that kern where it would lie without the
    /// kerning in some lines, and the core puts it where the kerning moved the second glyph. The
    /// core's edge then lies up to 1.15 points left of TextKit 2's, as between T and e beside an
    /// emoji in a 28-point heading.
    case kerning

    /// The core runs a selection that ends after U+2028, U+0085 or U+000C at the end of a line on
    /// to the width, as it runs one that ends after a line feed. TextKit 2 stops such a selection
    /// at the character.
    case lineSeparator

    /// TextKit 2 runs the frame of a link over a space that hangs past the width at the end of a
    /// line, and the core stops the frame at the width, as both stop a selection there.
    case hangingSpace

    /// TextKit 2 gives a composed character sequence of `NSString` one caret at its start, and the
    /// core gives each grapheme cluster its own. A Burmese sequence can hold several clusters,
    /// such as a letter and the vowel sign U+102C, so the core also has carets inside it.
    case composedSequence

    /// Both break a line inside such a sequence. TextKit 2 keeps the caret at the break at the start
    /// of the sequence, on the line above, and leaves the part before the break out of a selection.
    /// The core puts the caret at the start of the next line and selects the whole sequence.
    case brokenSequence

    /// TextKit 2 ends the frame of a link that ends inside a ligature at the link's last
    /// character, and the core ends it after the ligature, which draws in the link's color.
    case ligature

    /// The farthest in points that kerning moves an edge.
    static let kerningReach: CGFloat = 1.25
}

/// How a part of the core's geometry compares with TextKit 2's.
private enum Comparison: Equatable {
    case match
    case known(KnownGeometryDifference)
    case unexplained
}

/// A stretch of a line that a rectangle covers.
private struct LinePart {
    let line: Int
    let extent: ClosedRange<CGFloat>
}

/// The heights of the lines of a layout, which tell the line of a caret or a rectangle.
///
/// The core's carets and rectangles also cover the ink that a line draws past its box, and those of
/// TextKit 2 cover the box alone. So the comparison goes by the lines and not by the heights, and
/// the core's heights are checked against the core's own lines. In ASCII text no ink leaves its box,
/// so there the carets are as tall as those of TextKit 2.
private struct LineHeights {
    let heights: [Range<CGFloat>]

    /// Returns the index of the line that holds the middle of a rectangle.
    func line(of rect: CGRect) -> Int? {
        heights.firstIndex { $0.contains(rect.midY) }
    }

    /// Returns whether a rectangle is as tall as one of the lines and lies on it.
    func isAsTallAsItsLine(_ rect: CGRect) -> Bool {
        line(of: rect).map { heights[$0] == rect.minY..<rect.maxY } ?? false
    }

    func parts(of rects: [CGRect]) -> [LinePart] {
        rects.filter { $0.width > 0 }.map {
            LinePart(line: line(of: $0) ?? -1, extent: $0.minX...$0.maxX)
        }
    }
}

/// The stretches of each line that some parts cover, with stretches that touch merged.
private func coverage(_ parts: [LinePart]) -> [Int: [ClosedRange<CGFloat>]] {
    Dictionary(grouping: parts, by: \.line).mapValues { $0.map(\.extent) }.mapValues { stretches in
        var merged: [ClosedRange<CGFloat>] = []
        for stretch in stretches.sorted(by: { $0.lowerBound < $1.lowerBound }) {
            if let last = merged.last, stretch.lowerBound <= last.upperBound + 0.5 {
                merged[merged.count - 1] =
                    last.lowerBound...max(last.upperBound, stretch.upperBound)
            } else {
                merged.append(stretch)
            }
        }
        return merged
    }
}

/// Compares an edge in points with TextKit 2's.
///
/// An edge matches within half a point. An edge that lies left of TextKit 2's by no more than
/// kerning moves one differs by kerning.
private func compare(_ edge: CGFloat, _ expected: CGFloat) -> Comparison {
    let distance = expected - edge
    if abs(distance) <= 0.5 {
        return .match
    }
    return distance > 0 && distance <= KnownGeometryDifference.kerningReach
        ? .known(.kerning) : .unexplained
}

/// Compares the stretches of each line that the core covers with those that TextKit 2 covers,
/// edge by edge.
private func compareCoverage(_ parts: [LinePart], _ expected: [LinePart]) -> Comparison {
    let lines = coverage(parts)
    let expectedLines = coverage(expected)
    guard lines.keys == expectedLines.keys else {
        return .unexplained
    }
    var result = Comparison.match
    for (line, stretches) in lines {
        let other = expectedLines[line] ?? []
        guard stretches.count == other.count else {
            return .unexplained
        }
        for (stretch, expected) in zip(stretches, other) {
            for (edge, expectedEdge) in [
                (stretch.lowerBound, expected.lowerBound),
                (stretch.upperBound, expected.upperBound),
            ] {
                switch compare(edge, expectedEdge) {
                case .unexplained: return .unexplained
                case .known(let cause): result = .known(cause)
                case .match: break
                }
            }
        }
    }
    return result
}

/// The core's carets, hit tests, selections and links match TextKit 2's in each block whose lines
/// match, apart from known differences.
///
/// TextKit 2 moves the carets of some lines away from their text, such as the lines after the first
/// of a list item by the item's indent, while its selection of each character stays at the
/// character. So a caret matches when it lies at TextKit 2's caret or at an edge of TextKit 2's
/// selection of a composed character sequence beside it. A hit test matches when it finds TextKit
/// 2's offset, or an offset whose caret lies as near the point, give or take how far kerning moves
/// an edge. It also matches when TextKit 2 finds an offset on another line than the point's, as it
/// finds offset 0 below a line separator that ends the text. A link matches when its frames cover
/// what TextKit 2's frames cover, however many frames there are, because callers only test points
/// against the frames and unite them. The comparison runs at the standard text size for the reason
/// that ``coreDrawsBlocksLikeTextKit()`` gives.
@MainActor
@Test("The core's carets, hit tests, selections and links match TextKit 2's in matched blocks")
func coreGeometryMatchesTextKit() throws {
    let (matched, _) = try matchedBlocks(
        LayoutSamples.all() + drawingSamples,
        style: TextSize.standard.style,
        fonts: CoreFontState()
    )
    var checked: [String: Int] = [:]
    var known: [KnownGeometryDifference: Int] = [:]
    var unexplained: [String] = []
    var wrongHeights: [String] = []
    func record(_ kind: String, _ result: Comparison, _ description: @autoclosure () -> String) {
        checked[kind, default: 0] += 1
        switch result {
        case .unexplained: unexplained.append(description())
        case .known(let cause): known[cause, default: 0] += 1
        case .match: break
        }
    }
    for block in matched {
        let core = block.core
        let placed = PlacedText(block.place.fragment, of: block.place.document)
        let textKit = block.textKit
        let coreLines = LineHeights(heights: core.lines.indices.map(core.heights))
        let textKitLines = LineHeights(
            heights: textKit.lines.map { $0.bounds.minY..<$0.bounds.maxY }
        )
        let text = core.text
        let isASCII = text.utf8.count == text.utf16.count
        func checkHeights(of rects: [CGRect], _ kind: String) {
            wrongHeights += rects.filter { !coreLines.isAsTallAsItsLine($0) }.map {
                "\(block.name) \(kind) at \($0)"
            }
        }
        var boundaries = text.indices.map { $0.utf16Offset(in: text) }
        boundaries.append(core.textLength)
        func composedSequence(at offset: Int) -> Range<Int> {
            let sequence = (text as NSString).rangeOfComposedCharacterSequence(at: offset)
            return sequence.lowerBound..<sequence.upperBound
        }
        func isInsideComposedSequence(_ offset: Int) -> Bool {
            offset < core.textLength && composedSequence(at: offset).lowerBound < offset
        }
        let sequencesBeforeBreaks = zip(core.lines, textKit.lines).compactMap { line, textKitLine in
            let start = core.textRange(onLinesIn: line.baseline..<(line.baseline + 0.01)).lowerBound
            let expected = textKit.textRange(
                onLinesIn: textKitLine.baseline..<(textKitLine.baseline + 0.01)
            ).lowerBound
            return start == expected && isInsideComposedSequence(start)
                ? composedSequence(at: start).lowerBound..<start : nil
        }
        for (position, offset) in boundaries.enumerated() {
            let caret = placed.caretRect(at: offset)
            checkHeights(of: [caret], "caret")
            let expected = textKit.caretRect(at: offset)
            if abs(caret.minY - expected.minY) <= 0.01, abs(caret.maxY - expected.maxY) <= 0.01 {
                checked["caret as tall as TextKit 2's", default: 0] += 1
            } else if isASCII {
                wrongHeights.append("\(block.name) caret at \(caret), TextKit \(expected)")
            }
            let line = coreLines.line(of: caret)
            var edges = [expected.minX]
            for neighbor in [position - 1, position]
            where neighbor >= 0 && neighbor + 1 < boundaries.count {
                let sequence = composedSequence(at: boundaries[neighbor])
                let whole =
                    sequence.lowerBound..<max(sequence.upperBound, boundaries[neighbor + 1])
                for part in textKit.selectionRects(in: whole)
                where textKitLines.line(of: part.rect) == line {
                    edges += [part.rect.minX, part.rect.maxX]
                }
            }
            let nearest = edges.min { abs($0 - caret.minX) < abs($1 - caret.minX) } ?? 0
            let isOnLine = line != nil && line == textKitLines.line(of: expected)
            var result = isOnLine ? compare(caret.minX, nearest) : .unexplained
            if result == .unexplained, isOnLine, isInsideComposedSequence(offset) {
                result = .known(.composedSequence)
            }
            if result == .unexplained,
                let sequence = sequencesBeforeBreaks.first(where: { $0.upperBound == offset }),
                expected == textKit.caretRect(at: sequence.lowerBound)
            {
                result = .known(.brokenSequence)
            }
            record(
                "caret",
                result,
                "\(block.name) caret at \(offset): \(caret), TextKit \(expected)"
            )
        }
        for (index, line) in core.lines.enumerated() {
            for x in stride(from: 0.5, through: core.width - 0.5, by: 3) {
                let point = CGPoint(x: x, y: line.bounds.midY)
                guard let offset = placed.offset(closestTo: point) else {
                    record("hit", .unexplained, "\(block.name) hit at \(point): none")
                    continue
                }
                let expected = textKit.offset(closestTo: point)
                let found = placed.caretRect(at: offset)
                let other = placed.caretRect(at: expected)
                let matches =
                    offset == expected
                    || textKitLines.line(of: textKit.caretRect(at: expected)) != index
                    || (coreLines.line(of: found) == index && coreLines.line(of: other) == index
                        && abs(abs(found.minX - x) - abs(other.minX - x))
                            <= KnownGeometryDifference.kerningReach)
                var result = matches ? Comparison.match : .unexplained
                if !matches, isInsideComposedSequence(offset) {
                    let sequence = composedSequence(at: offset)
                    if (sequence.lowerBound...sequence.upperBound).contains(expected) {
                        result = .known(.composedSequence)
                    }
                }
                record(
                    "hit",
                    result,
                    "\(block.name) hit at \(point): \(offset), TextKit \(expected)"
                )
            }
        }
        var ranges: [Range<Int>] = [0..<core.textLength]
        var wordStart = 0
        for (offset, unit) in text.utf16.enumerated() where unit == 0x20 || unit == 0x0A {
            if offset > wordStart {
                ranges.append(wordStart..<offset)
            }
            wordStart = offset + 1
        }
        for line in core.lines {
            ranges.append(core.textRange(onLinesIn: line.baseline..<(line.baseline + 0.01)))
        }
        for index in boundaries.indices.dropFirst(3) where index % 7 == 0 {
            ranges.append(boundaries[index - 3]..<boundaries[index])
        }
        let units = Array(text.utf16)
        for range in ranges where !range.isEmpty {
            let selection = core.selectionRects(in: range).map(\.rect)
            checkHeights(of: selection, "selection")
            let selected = coreLines.parts(of: selection)
            let expected = textKitLines.parts(of: textKit.selectionRects(in: range).map(\.rect))
            var result = compareCoverage(selected, expected)
            if result == .unexplained, [0x2028, 0x85, 0x0C].contains(units[range.upperBound - 1]) {
                result = .known(.lineSeparator)
            }
            if result == .unexplained,
                [range.lowerBound, range.upperBound].contains(where: isInsideComposedSequence)
            {
                result = .known(.composedSequence)
            }
            let missingParts = sequencesBeforeBreaks.filter { range.contains($0.upperBound) }
                .flatMap { coreLines.parts(of: core.selectionRects(in: $0).map(\.rect)) }
            if result == .unexplained, !missingParts.isEmpty,
                compareCoverage(selected, expected + missingParts) != .unexplained
            {
                result = .known(.brokenSequence)
            }
            record("selection", result, "\(block.name) selection of \(range)")
        }
        for (link, other) in zip(core.links, textKit.links) {
            checkHeights(of: link.frames, "link")
            let frames = coreLines.parts(of: link.frames)
            let expected = textKitLines.parts(of: other.frames)
            var result =
                link.destination == other.destination
                ? compareCoverage(frames, expected) : .unexplained
            let withinWidth = other.frames.map { frame in
                CGRect(
                    x: frame.minX,
                    y: frame.minY,
                    width: max(0, min(frame.maxX, core.width) - frame.minX),
                    height: frame.height
                )
            }
            if result == .unexplained, link.destination == other.destination,
                compareCoverage(frames, textKitLines.parts(of: withinWidth)) != .unexplained
            {
                result = .known(.hangingSpace)
            }
            let end = NSMaxRange((text as NSString).range(of: link.text))
            if result == .unexplained, link.destination == other.destination,
                end < core.textLength,
                ["لا", "لأ", "لإ", "لآ"].contains(
                    (text as NSString).substring(with: NSRange(location: end - 1, length: 2))
                ),
                compareCoverage(
                    frames,
                    expected
                        + textKitLines.parts(
                            of: textKit.selectionRects(in: end..<(end + 1)).map(\.rect)
                        )
                ) == .match
            {
                result = .known(.ligature)
            }
            record("link", result, "\(block.name) link \(link.frames), TextKit \(other.frames)")
        }
        #expect(core.links.count == textKit.links.count, "\(block.name)")
    }
    print("Checked \(checked), known \(known)")
    #expect(unexplained.isEmpty, "\(unexplained.count) differ unexplained: \(unexplained)")
    #expect(wrongHeights.isEmpty, "\(wrongHeights.count) are not as tall: \(wrongHeights)")
    #expect(checked["caret", default: 0] > 8_000)
    #expect(checked["caret as tall as TextKit 2's", default: 0] > 12_000)
    #expect(checked["hit", default: 0] > 30_000)
    #expect(checked["selection", default: 0] > 3_000)
    #expect(checked["link", default: 0] > 5)
}
