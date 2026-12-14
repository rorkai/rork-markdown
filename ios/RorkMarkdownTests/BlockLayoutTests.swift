import Foundation
import RorkMarkdown
import Testing
import UIKit

/// One pixel in points, the tolerance for positions that a drawing rounds to the pixel grid.
private let pixel = 1 / InkCanvas.scale

@Test(
    "Consecutive baselines are as far apart as the line height asks and never closer than the font's natural height",
    arguments: TextSize.allCases,
    [
        LineHeightRule.natural, .exact(points: 24), .exact(points: 10), .multiple(factor: 1.5),
        .leading(increase: 6),
    ]
)
func baselineDistanceFollowsLineHeight(size: TextSize, rule: LineHeightRule) throws {
    var style = size.style
    style.body.lineHeight = rule
    let document = TestDocument.paragraph(LayoutSamples.latin + " " + LayoutSamples.latin)
    let block = try #require(document.blocks.first)
    let layout = BlockLayout(
        block: block,
        source: SourceSpan(document.source),
        style: style,
        width: LayoutSample.width
    )
    let font = style.body.font
    let natural = font.lineHeight + max(0, font.leading)
    let requested: CGFloat =
        switch rule {
        case .natural: natural
        case let .exact(points): points
        case let .multiple(factor): font.pointSize * factor
        case let .leading(increase): font.pointSize + increase
        }
    let expected = max(natural, requested)
    try #require(layout.lines.count >= 3, "The paragraph wraps to fewer than three lines.")
    for (above, below) in zip(layout.lines, layout.lines.dropFirst()) {
        #expect(
            abs(below.baseline - above.baseline - expected) <= 0.5,
            "Baselines are \(below.baseline - above.baseline) points apart, not \(expected)."
        )
    }
    let lines = CGFloat(layout.lines.count) * expected
    #expect(
        layout.height >= lines - 0.5 && layout.height <= lines + 1,
        "The block is \(layout.height) points tall for \(layout.lines.count) lines of \(expected)."
    )
}

@Test(
    "No line of any sample draws text into the line above or below it",
    arguments: try LayoutSamples.all(),
    TextSize.allCases
)
func lineInkStaysInsideItsLine(sample: LayoutSample, size: TextSize) {
    var style = size.style
    style.quoteRuleColor = .clear
    style.taskBox.borderColor = .clear
    style.taskBox.fillColor = .clear
    style.taskBox.checkColor = .clear
    var overlaps: [String] = []
    for (blockIndex, layout) in sample.layouts(style: style).enumerated() {
        for (index, line) in layout.lines.enumerated() {
            guard let ink = InkCanvas(layout, line: index, traits: size.traits).inkBounds else {
                continue
            }
            if ink.minY < line.bounds.minY - pixel || ink.maxY > line.bounds.maxY + pixel {
                overlaps.append(
                    "block \(blockIndex) line \(index) has ink from \(ink.minY) to \(ink.maxY) "
                        + "in a line from \(line.bounds.minY) to \(line.bounds.maxY)"
                )
            }
        }
    }
    #expect(overlaps.isEmpty, "\(overlaps.count) lines overlap: \(overlaps)")
}

@Test(
    "No sample draws ink outside the bounds its layout reserves for drawing",
    arguments: try LayoutSamples.all(),
    TextSize.allCases
)
func blockInkStaysInsideItsFrame(sample: LayoutSample, size: TextSize) {
    for layout in sample.layouts(style: size.style) {
        guard let ink = InkCanvas(layout, traits: size.traits).inkBounds else {
            continue
        }
        #expect(
            layout.drawingBounds.insetBy(dx: -pixel, dy: -pixel).contains(ink),
            "Ink covers \(ink.debugDescription) outside \(layout.drawingBounds.debugDescription)."
        )
    }
}

@Test(
    "A code line with a tab scrolls far enough to show its ink and no farther",
    arguments: [
        "abcde\t" + String(repeating: "\u{05E9}", count: 42),
        "1234\t" + String(repeating: "X", count: 44),
        "\t" + String(repeating: "x", count: 28),
    ]
)
func tabbedCodeLineScrollsToItsInk(line: String) throws {
    let style = TextSize.standard.style
    let document = TestDocument([.code(info: "", lines: [line])])
    let block = try #require(document.blocks.first)
    let layout = BlockLayout(
        block: block,
        source: SourceSpan(document.source),
        style: style,
        width: LayoutSample.width
    )
    let canvas = InkCanvas(width: layout.contentWidth * 2, height: layout.height) { context in
        layout.draw(in: context, for: .standard)
    }
    let ink = try #require(canvas.inkBounds)
    let sideBearing: CGFloat = 4
    #expect(ink.maxX <= layout.contentWidth)
    #expect(
        layout.contentWidth
            <= max(layout.width, ink.maxX + style.codeBlockPadding.right + sideBearing).rounded(.up)
    )
}

@Test(
    "Drawing a block line by line paints the same pixels as drawing it whole",
    arguments: try LayoutSamples.all()
)
func lineDrawingMatchesBlockDrawing(sample: LayoutSample) {
    for layout in sample.layouts(style: TextSize.standard.style) {
        let whole = InkCanvas(layout)
        let lineByLine = InkCanvas(width: layout.width, height: layout.height) { context in
            for index in layout.lines.indices {
                layout.draw(lines: index..<(index + 1), in: context, for: .standard)
            }
        }
        #expect(whole.differingPixels(from: lineByLine) == 0)
    }
}

@Test("Layouts built and drawn on other threads match those built and drawn on the main thread")
@MainActor
func backgroundLayoutMatchesMainLayout() async throws {
    let samples = try LayoutSamples.all()
    let style = TextSize.standard.style
    let reference = samples.map { sample in
        sample.layouts(style: style).map { layout in
            (layout.height, layout.lines, InkCanvas(layout))
        }
    }
    let background = await withTaskGroup(of: (Int, [(CGFloat, [LaidOutLine], InkCanvas)]).self) {
        group in
        for (index, sample) in samples.enumerated() {
            group.addTask { @concurrent in
                let results = sample.layouts(style: style).map { layout in
                    (layout.height, layout.lines, InkCanvas(layout))
                }
                return (index, results)
            }
        }
        var results = [[(CGFloat, [LaidOutLine], InkCanvas)]](repeating: [], count: samples.count)
        for await (index, result) in group {
            results[index] = result
        }
        return results
    }
    for (index, sample) in samples.enumerated() {
        #expect(background[index].count == reference[index].count)
        for (built, expected) in zip(background[index], reference[index]) {
            #expect(built.0 == expected.0, "\(sample.name) has another height off the main thread.")
            #expect(built.1 == expected.1, "\(sample.name) has other lines off the main thread.")
            #expect(built.2 == expected.2, "\(sample.name) draws other pixels off the main thread.")
        }
    }
}

@Test("A layout draws in the colors of the traits it is given, without a new layout")
func drawingResolvesColorsWithTraits() throws {
    let document = TestDocument.paragraph(LayoutSamples.latin)
    let block = try #require(document.blocks.first)
    let layout = BlockLayout(
        block: block,
        source: SourceSpan(document.source),
        style: TextSize.standard.style,
        width: LayoutSample.width
    )
    let dark = UITraitCollection.traits(.dark, .large)
    let lightInk = InkCanvas(layout, traits: .standard).meanInkBrightness
    let darkInk = InkCanvas(layout, traits: dark).meanInkBrightness
    #expect(lightInk < 64, "Text in light appearance is not dark, its brightness is \(lightInk).")
    #expect(darkInk > 192, "Text in dark appearance is not light, its brightness is \(darkInk).")
}

@Test(
    "A block nested twenty thousand levels deep lays out and draws its text inside its width",
    arguments: [RecordKind.quote, .emphasis]
)
func deeplyNestedBlockLaysOut(kind: RecordKind) throws {
    let depth = 20_000
    let text = "Deep text"
    let marker = kind == .quote ? "> " : "_"
    let source = Array((String(repeating: marker, count: depth) + text).utf16)
    let end = UInt32(source.count)
    let textStart = end - UInt32(text.utf16.count)
    func record(_ kind: RecordKind, depth: Int, size: Int, start: UInt32) -> PatchRecord {
        PatchRecord(
            kind: kind,
            flags: 0,
            depth: UInt16(depth),
            size: UInt32(size),
            start: start,
            end: end,
            values: [0, 0, 0, 0],
            strings: []
        )
    }
    var records: [PatchRecord] = []
    if kind == .emphasis {
        records.append(record(.paragraph, depth: 0, size: depth + 2, start: 0))
    }
    let offset = records.count
    for level in 0..<depth {
        let start = UInt32(level * marker.utf16.count)
        records.append(record(kind, depth: level + offset, size: depth - level + 1, start: start))
    }
    if kind == .quote {
        records.append(record(.paragraph, depth: depth, size: 2, start: textStart))
        records[0].size += 1
        for index in 1..<depth {
            records[index].size += 1
        }
    }
    records.append(record(.text, depth: records.count, size: 1, start: textStart))
    var style = TextSize.standard.style
    style.quoteRuleColor = .clear
    let layout = BlockLayout(
        block: PatchBlock(id: 1, records: records),
        source: SourceSpan(source),
        style: style,
        width: LayoutSample.width
    )
    #expect(!layout.lines.isEmpty)
    let ink = try #require(InkCanvas(layout).inkBounds, "The nested text draws nothing.")
    #expect(
        ink.minX >= -pixel && ink.maxX <= layout.width + pixel,
        "The nested text draws from \(ink.minX) to \(ink.maxX), outside the block's width."
    )
}

@Test(
    "Laying out a block unit by unit puts every line where laying it out whole does",
    arguments: LayoutSamples.blockTypes.filter { $0.name.contains("list") } + [
        LayoutSample(
            name: "long code block",
            document: TestDocument([
                .code(info: "", lines: (1...70).map { "let value\($0) = scale(\($0), by: 2)" })
            ])
        ),
        LayoutSample(
            name: "long HTML block",
            document: TestDocument([
                .html(lines: (1...70).map { "<p>Row \($0) of the table</p>" })
            ])
        ),
    ],
    [LineHeightRule.natural, .exact(points: 24)]
)
func unitLayoutMatchesWholeLayout(sample: LayoutSample, rule: LineHeightRule) throws {
    for size in TextSize.allCases {
        var style = size.style
        style.body.lineHeight = rule
        style.code.lineHeight = rule
        let block = try #require(sample.document.blocks.first)
        let whole = BlockLayout(
            block: block,
            source: SourceSpan(sample.document.source),
            style: style,
            width: LayoutSample.width
        )
        let units = LayoutUnits(of: block, source: sample.document.source)
        var origin: CGFloat = 0
        var baselines: [CGFloat] = []
        var previous: BlockLayout?
        for unit in 0..<units.count {
            let layout = BlockLayout(
                block: units[unit].block,
                source: units[unit].source,
                style: style,
                width: LayoutSample.width,
                children: units[unit].children
            )
            if let previous {
                origin += previous.advance + layout.leadingSpacing
            }
            baselines += layout.lines.map { origin + $0.baseline }
            previous = layout
        }
        let wholeBaselines = whole.lines.map(\.baseline)
        let largestDifference = zip(baselines, wholeBaselines).map { abs($0 - $1) }.max() ?? 0
        #expect(units.count > 1, "The sample lays out as one unit.")
        #expect(baselines.count == wholeBaselines.count)
        #expect(
            largestDifference < 0.01,
            "At \(size), a unit's line sits \(largestDifference) points from where the whole block puts it."
        )
        let height = origin + (previous?.height ?? 0)
        #expect(
            abs(height - whole.height) <= 1,
            "The units are \(height) tall, the block \(whole.height)."
        )
    }
}
