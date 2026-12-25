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
    style.lists.updateEach { list in
        list.taskBox.borderColor = .clear
        list.taskBox.fillColor = .clear
        list.taskBox.checkColor = .clear
    }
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

/// The test lays out every sample once before it compares.
///
/// The first layout of a text in a process can give some glyphs advances that differ by up to
/// 1.4e-8 points from every later layout of that text, on any thread. Core Text did so for the
/// level 3 heading in SF at 20 points on the iOS 26.1 simulator, and the comparison without
/// this first layout failed there, but it passed on 27.2 (2026-12-16).
@Test("Layouts built and drawn on other threads match those built and drawn on the main thread")
@MainActor
func backgroundLayoutMatchesMainLayout() async throws {
    let samples = try LayoutSamples.all()
    let style = TextSize.standard.style
    for sample in samples {
        _ = sample.layouts(style: style)
    }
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

/// A width at which no last line of the samples only just fits.
///
/// The font sets the period at the end of a paragraph closer to the text if a line break follows
/// it, which a unit does not have. A last line that just fits can therefore wrap in the unit alone.
private let widthWithoutTightLines: CGFloat = 350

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
            width: widthWithoutTightLines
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
                width: widthWithoutTightLines,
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

@Test(
    "Indented paragraphs that run right to left put their markers, tabs and lines where the same paragraphs left to right do, mirrored"
)
func rightToLeftParagraphsMirrorIndents() throws {
    func document(_ words: [String]) -> TestDocument {
        let long = Array(repeating: words[7], count: 8).joined(separator: " ")
        let ordered = { (word: String) in
            TestBlock.list(TestList(isOrdered: true, items: [(nil, [.paragraph([.text(word)])])]))
        }
        return TestDocument([
            .heading(2, [.text("\t" + words[0])]),
            .list(
                TestList(items: [
                    (
                        nil,
                        [
                            .paragraph([.text(words[1])]),
                            .list(TestList(items: [(nil, [.paragraph([.text(long)])])])),
                        ]
                    ),
                    (false, [.paragraph([.text(words[2])])]),
                    (nil, [ordered(words[3])]),
                ])
            ),
            .quote([
                .paragraph([.text(words[4])]),
                .list(TestList(items: [(nil, [ordered(words[5])]), (nil, [ordered(words[6])])])),
            ]),
        ])
    }
    let leftToRight = document([
        "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "fresh white cheese",
    ])
    let rightToLeft = document([
        "خبز", "جبن", "تفاح", "ماء", "قبعة", "معطف", "مظلة", "جبن أبيض طازج",
    ])
    var style = TextSize.standard.style
    style.headingPadding = style.headingPadding.map { _ in
        BlockPadding(top: 0, left: 6, bottom: 0, right: 18)
    }
    let paddingShifts: [CGFloat] = [12, 0, 0]
    for (index, shift) in paddingShifts.enumerated() {
        let left = BlockLayout(
            block: leftToRight.blocks[index],
            source: SourceSpan(leftToRight.source),
            style: style,
            width: LayoutSample.width
        )
        let right = BlockLayout(
            block: rightToLeft.blocks[index],
            source: SourceSpan(rightToLeft.source),
            style: style,
            width: LayoutSample.width
        )
        let expected = leadingEdges(of: left, isRightToLeft: false).map { $0 + shift }
        let mirrored = leadingEdges(of: right, isRightToLeft: true)
        #expect(
            mirrored.count == expected.count,
            "Block \(index) has \(mirrored.count) edges right to left and \(expected.count) left to right."
        )
        let largest = zip(expected, mirrored).map { abs($0 - $1) }.max() ?? 0
        #expect(
            largest <= 0.5,
            "Block \(index) puts an edge \(largest) points from its mirror, at \(mirrored) rather than \(expected)."
        )
    }
}

/// Returns the distance in points from the leading edge of a block to where each part of each of
/// its paragraphs starts.
///
/// The parts of a paragraph are its tabs and the runs of text between them. The last part holds
/// the paragraph's text, and also gives where its first character on the second line starts. The
/// others give where they start on the first line.
private func leadingEdges(of layout: BlockLayout, isRightToLeft: Bool) -> [CGFloat] {
    let units = Array(layout.text.utf16)
    var paragraphs: [[Range<Int>]] = [[]]
    var start = 0
    for (offset, unit) in units.enumerated() where unit == 0x09 || unit == 0x0A {
        if start < offset {
            paragraphs[paragraphs.count - 1].append(start..<offset)
        }
        if unit == 0x09 {
            paragraphs[paragraphs.count - 1].append(offset..<offset + 1)
        } else {
            paragraphs.append([])
        }
        start = offset + 1
    }
    if start < units.count {
        paragraphs[paragraphs.count - 1].append(start..<units.count)
    }
    var edges: [CGFloat] = []
    for parts in paragraphs {
        for (index, part) in parts.enumerated() {
            let rects = layout.selectionRects(in: part).map(\.rect)
            guard let first = rects.first else {
                continue
            }
            var starts = [rects.dropFirst().reduce(first) { $0.union($1) }]
            if index == parts.count - 1 {
                starts = [first]
                let characters = part.lazy.compactMap {
                    layout.selectionRects(in: $0..<$0 + 1).first?.rect
                }
                if let wrapped = characters.first(where: { $0.minY > first.minY }) {
                    starts.append(wrapped)
                }
            }
            edges += starts.map { isRightToLeft ? layout.width - $0.maxX : $0.minX }
        }
    }
    return edges
}

@Test(
    "The parts of a line that hold a range are the ones that a selection of the range covers",
    arguments: [
        "The office fills with rain that fell for most of the day.",
        "Rain fell for \u{202E}most of the\u{202C} day and the gauge counted it.",
        "Rain שלום 123 fell for most of the day. חברים יקרים",
    ]
)
func extentsMatchSelections(text: String) throws {
    let document = TestDocument.paragraph(text)
    let layout = BlockLayout(
        block: try #require(document.blocks.first),
        source: SourceSpan(document.source),
        style: TextSize.standard.style,
        width: 150
    )
    try #require(layout.lines.count >= 3)
    for line in layout.lines.indices {
        let characters = layout.start(ofLine: line)..<layout.start(ofLine: line + 1)
        for start in characters {
            for end in start + 1..<characters.upperBound + 1 {
                let selected = layout.selectionRects(in: start..<end).map(\.rect)
                let parts = layout.extents(of: [start..<end], onLine: line)[0]
                let left = try #require(selected.map(\.minX).min())
                let right = try #require(selected.map(\.maxX).max())
                #expect(abs(try #require(parts.map(\.lowerBound).min()) - left) < 0.01)
                #expect(abs(try #require(parts.map(\.upperBound).max()) - right) < 0.01)
            }
        }
    }
}

@Test(
    "Each line of a quote whose paragraphs run in both directions has the quote's rule on the side where the line starts"
)
func mixedDirectionQuoteRuleFollowsEachParagraph() throws {
    let latin = "Pack a light coat for the walk along the shore in the evening."
    let arabic = "احمل معطفًا خفيفًا للمشي على الشاطئ في المساء قبل أن يبرد الهواء."
    let document = TestDocument([
        .quote([.paragraph([.text(latin)]), .paragraph([.text(arabic)])]),
        .quote([.paragraph([.text(arabic)]), .paragraph([.text(latin)])]),
    ])
    var ruleStyle = TextSize.standard.style
    ruleStyle.quoteTextColor = .clear
    var textStyle = TextSize.standard.style
    textStyle.quoteRuleColor = .clear
    for (blockIndex, block) in document.blocks.enumerated() {
        let rules = BlockLayout(
            block: block,
            source: SourceSpan(document.source),
            style: ruleStyle,
            width: LayoutSample.width
        )
        let text = BlockLayout(
            block: block,
            source: SourceSpan(document.source),
            style: textStyle,
            width: LayoutSample.width
        )
        var directions: Set<Bool> = []
        for (index, line) in text.lines.enumerated() {
            let rule = try #require(InkCanvas(rules, line: index).inkBounds)
            let ink = try #require(InkCanvas(text, line: index).inkBounds)
            let middle = CGPoint(x: text.width / 2, y: line.bounds.midY)
            let isRightToLeft = text.isRightToLeft(at: text.offset(closestTo: middle))
            directions.insert(isRightToLeft)
            #expect(
                isRightToLeft ? rule.minX >= ink.maxX : rule.maxX <= ink.minX,
                "Line \(index) of quote \(blockIndex) has its rule from \(rule.minX) to \(rule.maxX) and text from \(ink.minX) to \(ink.maxX)."
            )
        }
        #expect(directions.count == 2, "Quote \(blockIndex) does not hold both directions.")
    }
}
