import CoreText
import RorkMarkdown
import Testing
import UIKit

@MainActor
@Test(
    "Task boxes and bullets draw from runs as the tiles draw them at each text size, at 2x and 3x, in light and dark"
)
func listMarkersDrawLikeTiles() throws {
    let samples = try LayoutSamples.all().filter { $0.name == "task list" } + listMarkerSamples
    let kinds = try expectDrawingLikeTiles(samples) { LayoutStyle.standard(for: $0) }
    #expect(
        kinds.contains {
            switch $0 {
            case .uncheckedTaskBox, .checkedTaskBox: true
            default: false
            }
        }
    )
    #expect(kinds.contains(.checkMark))
    #expect(Bullet.allCases.allSatisfy { kinds.contains(.bullet($0)) })
}

@MainActor
@Test(
    "Strikethroughs and underlines draw from runs as the tiles draw them at each text size, at 2x and 3x, in light and dark"
)
func textDecorationsDrawLikeTiles() throws {
    let kinds = try expectDrawingLikeTiles(textDecorationSamples) { traits in
        var style = LayoutStyle.standard(for: traits)
        style.link.isUnderlined = true
        return style
    }
    #expect(kinds.contains(.strikethrough))
    #expect(kinds.contains(.underline))
}

/// Expects the runs and rectangles of each layout of some samples to draw as its tiles draw it, at
/// each text size, at 2x and 3x, in light and dark.
///
/// The layouts in dark place their underlines and strikethroughs before the first draw asks for
/// them, so both ways of getting the rectangles are compared.
///
/// - Parameters:
///   - samples: The samples to lay out.
///   - style: The style to lay out with for some traits.
/// - Returns: The kinds of the rectangles that were drawn.
/// - Throws: An error when a sample has no layout.
@MainActor
private func expectDrawingLikeTiles(
    _ samples: [LayoutSample],
    style: (UITraitCollection) -> LayoutStyle
) throws -> [TextRectangle.Kind] {
    var kinds: [TextRectangle.Kind] = []
    for size in TextSize.allCases {
        for scale in [2, 3] as [CGFloat] {
            for appearance in [UIUserInterfaceStyle.light, .dark] {
                let traits = UITraitCollection.traits(appearance, size.category)
                    .replacing(UITraitDisplayScale.self, value: scale)
                let style = style(traits)
                for sample in samples {
                    let name = "\(sample.name), \(size), \(scale)x, \(traits.userInterfaceStyle)"
                    for layout in try sample.layouts(style: style) {
                        if appearance == .dark {
                            layout.prepareForDrawing()
                        }
                        let lines = 0..<layout.lines.count
                        let runs = layout.glyphRuns(lines: lines)
                        let rectangles = layout.rectangles(lines: lines, scale: scale)
                        kinds += rectangles.map(\.kind)
                        let expected = InkCanvas(layout, traits: traits, scale: scale)
                        let drawn = InkCanvas(
                            width: layout.width,
                            height: layout.height,
                            scale: scale
                        ) { context in
                            traits.performAsCurrent {
                                GlyphRenderer.draw(runs, rectangles: rectangles, in: context)
                            }
                        }
                        let width = expected.pixelWidth
                        #expect(
                            pixelsDiffering(drawn.pixels, expected.pixels, width: width) == 0,
                            "\(name)"
                        )
                    }
                }
            }
        }
    }
    return kinds
}

/// Returns the number of pixels that differ by more than two levels in some channel, in two
/// images of the same width.
///
/// Rows whose bytes are equal are skipped with `memcmp`, because a loop over every byte takes
/// most of the test's time in a Debug build.
private func pixelsDiffering(_ drawn: [UInt8], _ expected: [UInt8], width: Int) -> Int {
    let rowLength = width * 4
    let length = min(drawn.count, expected.count)
    return drawn.withUnsafeBufferPointer { drawn in
        expected.withUnsafeBufferPointer { expected in
            guard let drawnBase = drawn.baseAddress, let expectedBase = expected.baseAddress else {
                return 0
            }
            var count = 0
            for row in stride(from: 0, to: length, by: rowLength) {
                let end = min(row + rowLength, length)
                guard memcmp(drawnBase + row, expectedBase + row, end - row) != 0 else {
                    continue
                }
                for start in stride(from: row, to: end, by: 4) {
                    var isDifferent = false
                    for index in start..<start + 4 {
                        isDifferent =
                            isDifferent || abs(Int(drawn[index]) - Int(expected[index])) > 2
                    }
                    count += isDifferent ? 1 : 0
                }
            }
            return count
        }
    }
}

/// A bullet of each level, and task lists nested in a list and a quote and running right to left,
/// which put their boxes at other places within a pixel than the task list of ``LayoutSamples``.
let listMarkerSamples: [LayoutSample] = [
    LayoutSample(
        name: "bullet of each level",
        document: TestDocument([
            (1...2).reduce(
                TestBlock.list(TestList(items: [(nil, [.paragraph([.text("Two bottles")])])]))
            ) { list, _ in
                .list(TestList(items: [(nil, [.paragraph([.text("Water")]), list])]))
            }
        ])
    ),
    LayoutSample(
        name: "nested task list in a quote",
        document: TestDocument([
            .quote([
                .list(
                    TestList(items: [
                        (
                            false,
                            [
                                .paragraph([.text("Pack for the trip")]),
                                .list(
                                    TestList(items: [
                                        (true, [.paragraph([.text("Maps and tickets")])]),
                                        (false, [.paragraph([.text("A light coat")])]),
                                    ])
                                ),
                            ]
                        ),
                        (
                            true,
                            [
                                .paragraph([
                                    .text(
                                        "Book the hotel and ask for a room with a view of the sea"
                                    )
                                ])
                            ]
                        ),
                    ])
                )
            ])
        ])
    ),
    LayoutSample(
        name: "right-to-left task list",
        document: TestDocument([
            .list(
                TestList(items: [
                    (true, [.paragraph([.text("לקנות לחם טרי וגבינה לארוחת הבוקר של מחר")])]),
                    (false, [.paragraph([.text("להשקות את העציצים")])]),
                ])
            )
        ])
    ),
]

/// Struck text and links in many fonts and directions, at line breaks and beside glyphs that
/// reach below the baseline, which the tests also lay out with underlined links.
let textDecorationSamples: [LayoutSample] = {
    let link = "https://example.com"
    let mixed: [TestInline] = [
        .text("the gjpqy jar, "), .strong([.text("the bold box")]), .text(" and "),
        .emphasis([.text("a slanted figure")]), .text(" with "), .code("make test"),
    ]
    return [
        LayoutSample(
            name: "struck and underlined text across lines",
            document: TestDocument([
                .paragraph([
                    .text("Pack "), .strikethrough(mixed), .text(" then "),
                    .link(link, [.text("read the typography guide, page 12, quickly")]),
                    .text(" or "), .strikethrough([.link(link, [.text("an older guide")])]),
                    .text(". " + LayoutSamples.latin),
                ])
            ])
        ),
        LayoutSample(
            name: "struck heading",
            document: TestDocument([
                .heading(2, [.text("Plans for "), .strikethrough([.text("Monday, July 4 🎉")])])
            ])
        ),
        LayoutSample(
            name: "links in several fonts",
            document: TestDocument([
                .paragraph([
                    .link(link, [.text("Plain "), .strong([.text("bold")]), .code("code")]),
                    .text(" and "),
                    .link(link, [.strong([.text("Bold")]), .text(" plain"), .code("gyp")]),
                    .text(" or "),
                    .link(link, [.emphasis([.text("quietly")]), .text(" typed")]),
                ])
            ])
        ),
        LayoutSample(
            name: "struck and underlined emoji and Han",
            document: TestDocument([
                .paragraph([
                    .strikethrough([.text("Party 🎉 at 漢字かな, quickly")]), .text(" and "),
                    .link(link, [.text("party 🎉 time, 漢字 jpg")]),
                ])
            ])
        ),
        LayoutSample(
            name: "links in Chinese, Japanese and Korean",
            document: TestDocument([
                .paragraph([
                    .link(link, [.text("文")]), .text(" "), .link(link, [.text("（文）")]),
                    .text(" と "), .link(link, [.text("かがみ、カタログ。")]), .text(" "),
                    .link(link, [.text("한국어")]),
                ])
            ])
        ),
        LayoutSample(
            name: "struck right-to-left text",
            document: TestDocument([
                .paragraph([
                    .text("Q "), .strikethrough([.text("abc שלום עולם def")]), .text(" Q "),
                    .link(link, [.text("abc שלום עולם def")]),
                ]),
                .paragraph([
                    .text("אל "), .strikethrough([.text("תשכחו לבדוק")]), .text(" את "),
                    .link(link, [.text("מזג האוויר")]), .text(" לפני היציאה."),
                ]),
                .paragraph([
                    .strikethrough([.text("שָׁלוֹם")]), .text(" ו"),
                    .link(link, [.text("שָׁלוֹם")]),
                ]),
            ])
        ),
        LayoutSample(
            name: "descenders beside links",
            document: TestDocument([
                .paragraph([
                    .link(link, [.text("ab")]), .text("gy "), .text("gy"),
                    .link(link, [.text("ab")]), .text(" "), .strikethrough([.text("f")]),
                    .text("f"), .link(link, [.text("(y)")]), .text(" _"),
                    .link(link, [.text("_")]),
                ])
            ])
        ),
        LayoutSample(
            name: "struck items in a quote",
            document: TestDocument([
                .quote([
                    .list(
                        TestList(items: [
                            (nil, [.paragraph([.strikethrough([.text("Buy jam and yogurt")])])]),
                            (nil, [.paragraph([.link(link, [.text("Pay the gym fee")])])]),
                        ])
                    )
                ])
            ])
        ),
    ]
}()

@MainActor
@Test("Glyphs of a run that overlap merge in a font that Core Graphics merges them in")
func overlappingGlyphsOfARunMerge() throws {
    let font = try #require(UIFont(name: "ArialMT", size: 40))
    let characters = Array("Wmoxe".utf16)
    var glyphs = [CGGlyph](repeating: 0, count: characters.count)
    CTFontGetGlyphsForCharacters(font as CTFont, characters, &glyphs, characters.count)
    let positions = glyphs.indices.map { CGPoint(x: 10 + 13 * CGFloat($0), y: 50.3) }
    let color = UIColor.red.withAlphaComponent(0.6)
    func largestAlpha(_ runs: [GlyphRun]) -> UInt8? {
        let canvas = InkCanvas(width: 100, height: 100) { GlyphRenderer.draw(runs, in: $0) }
        return stride(from: 3, to: canvas.pixels.count, by: 4).map { canvas.pixels[$0] }.max()
    }
    let together = GlyphRun(font: font, glyphs: glyphs, positions: positions, color: color)
    let apart = zip(glyphs, positions).map {
        GlyphRun(font: font, glyphs: [$0], positions: [$1], color: color)
    }
    #expect(largestAlpha([together]) == 153)
    #expect(try #require(largestAlpha(apart)) > 200)
}

@MainActor
@Test("A color outside sRGB draws clamped to sRGB, also on a display that could show it")
func wideColorsDrawClamped() throws {
    let frame = CGRect(x: 0, y: 0, width: 1, height: 1)
    let space = try #require(CGColorSpace(name: CGColorSpace.displayP3))
    func pixel(_ draw: (CGContext) -> Void) throws -> [UInt8] {
        let context = try #require(
            CGContext(
                data: nil,
                width: 1,
                height: 1,
                bitsPerComponent: 8,
                bytesPerRow: 4,
                space: space,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            )
        )
        draw(context)
        let data = try #require(context.data)
        return Array(UnsafeRawBufferPointer(start: data, count: 4))
    }
    let red = UIColor(displayP3Red: 1, green: 0, blue: 0, alpha: 1)
    let drawn = try pixel { context in
        let rectangle = TextRectangle(kind: .rule, frame: frame, color: red)
        GlyphRenderer.draw([], rectangles: [rectangle], in: context)
    }
    let clamped = try pixel { context in
        context.setFillColor(CGColor(srgbRed: 1, green: 0, blue: 0, alpha: 1))
        context.fill(frame)
    }
    let unclamped = try pixel { context in
        context.setFillColor(red.cgColor)
        context.fill(frame)
    }
    #expect(drawn == clamped)
    #expect(drawn != unclamped)
}

@MainActor
@Test("The first line of a paragraph over 10,240 UTF-16 code units kerns like that of a short one")
func veryLongParagraphKernsLikeAShortOne() throws {
    let style = LayoutStyle.standard(for: .standard)
    let firstLines = try [50, 5_000].map { count in
        let sample = LayoutSample(
            name: "\(count) kerned words",
            document: TestDocument([.paragraph([.text(String(repeating: "To ", count: count))])])
        )
        let layout = try #require(try sample.layouts(style: style).first)
        try #require(layout.lines.count > 1)
        return layout.glyphRuns(lines: 0..<1).map(\.positions)
    }

    #expect(firstLines[0] == firstLines[1])
}

@MainActor
@Test(
    "The ink that a layout measures holds the ink that its glyphs and rectangles draw at each text size, at 1x, 2x and 3x"
)
func measuredInkHoldsDrawnInk() throws {
    let samples = try LayoutSamples.all() + drawingSamples
    var checked = 0
    for size in TextSize.allCases {
        var style = size.style
        style.link.isUnderlined = true
        for sample in samples {
            for layout in try sample.layouts(style: style) {
                for scale: CGFloat in [1, 2, 3] {
                    let canvas = InkCanvas(
                        width: layout.contentWidth,
                        height: layout.height,
                        scale: scale
                    ) { context in
                        layout.draw(lines: layout.lines.indices, in: context, for: .standard)
                    }
                    guard let drawn = canvas.inkBounds else {
                        continue
                    }
                    let measured = try #require(layout.horizontalInkExtent, "\(sample.name)")
                    #expect(
                        measured.lowerBound <= drawn.minX && drawn.maxX <= measured.upperBound,
                        "\(sample.name) at \(size) and \(scale)x: \(measured) holds no \(drawn)"
                    )
                    checked += 1
                }
            }
        }
    }
    #expect(checked > 300)
}

@MainActor
@Test(
    "A layout finds the lines that draw into a band as a walk over every line finds them"
)
func linesDrawingIntoABandMatchAWalkOverEveryLine() throws {
    let style = TextSize.standard.style
    let separators = [
        "A line that ends at a separator\u{2028}",
        "\u{2028}",
        "Two\u{2028}\u{2028}separators",
        "Lines\u{2028}\u{2028}\u{2028}",
    ].map {
        LayoutSample(name: $0.debugDescription, document: TestDocument([.paragraph([.text($0)])]))
    }
    var layouts: [(name: String, layout: CoreBlockLayout)] = []
    for sample in try LayoutSamples.all() + drawingSamples + separators {
        for (index, layout) in try sample.layouts(style: style).enumerated() {
            layouts.append(("\(sample.name) block \(index)", layout))
        }
    }
    var bands = 0
    for (name, layout) in layouts {
        let heights = layout.lines.indices.map {
            (top: layout.top(ofLines: $0..<$0 + 1), bottom: layout.bottom(ofLines: $0..<$0 + 1))
        }
        for fragmentTop: CGFloat in [0, 0.1, 333.3, 1_687.6] {
            var edges = Array(
                stride(from: fragmentTop - 240, through: fragmentTop + layout.height + 16, by: 16)
            )
            for line in heights {
                edges += [fragmentTop + line.top, fragmentTop + line.bottom]
            }
            for edge in edges {
                for band in [edge - 224..<edge, edge..<edge + 224, edge..<edge + 16] {
                    let drawing = heights.indices.filter {
                        fragmentTop + heights[$0].bottom > band.lowerBound
                            && fragmentTop + heights[$0].top < band.upperBound
                    }
                    let found = layout.lineIndices(drawingIn: band, placedAt: fragmentTop)
                    if let first = drawing.first, let last = drawing.last {
                        #expect(
                            found == RangeSet(first..<last + 1),
                            "\(name) at \(fragmentTop) in \(band)"
                        )
                    } else {
                        #expect(found.isEmpty, "\(name) at \(fragmentTop) in \(band)")
                    }
                    bands += 1
                }
            }
        }
    }
    #expect(bands > 40_000)
}

@Test(
    "A search over line heights that reach above earlier lines and below later ones finds the lines in a band as a walk over every line finds them",
    arguments: [1, 9, 32, 33, 100, 320]
)
func lineHeightsMatchAWalkWhenInkCrossesLines(lineCount: Int) {
    let reaches: [Range<CGFloat>] = [
        0..<10, 0..<10, -70..<10, 0..<270, 0..<10, 10..<20, -5..<5, 60..<60, 10..<20,
    ]
    let lines = (0..<lineCount).map { index in
        let reach = reaches[index % reaches.count]
        let top = CGFloat(index) * 10
        return top + reach.lowerBound..<top + reach.upperBound
    }
    let heights = LineHeights(lineCount: lineCount) { lines[$0] }
    for fragmentTop: CGFloat in [0, 1_687.6] {
        for start in stride(from: -80, through: CGFloat(lineCount) * 10 + 280, by: 4) {
            for height: CGFloat in [1, 8, 40] {
                let band = fragmentTop + start..<fragmentTop + start + height
                let inside = lines.indices.filter {
                    fragmentTop + lines[$0].upperBound > band.lowerBound
                        && fragmentTop + lines[$0].lowerBound < band.upperBound
                }
                let found = heights.lines(in: band, placedAt: fragmentTop) { lines[$0] }
                if let first = inside.first, let last = inside.last {
                    #expect(found == first..<last + 1, "\(fragmentTop) \(band)")
                } else {
                    #expect(found.isEmpty, "\(fragmentTop) \(band)")
                }
            }
        }
    }
}

@Test(
    "The rectangles that a layout prepares for drawing equal those that it places when a draw asks for them, with underlined links at 1x, 1.5x, 2x and 3x"
)
func preparedRectanglesMatchThoseOfEachRequest() throws {
    var style = LayoutStyle.standard(for: .standard)
    style.link.isUnderlined = true
    var compared = 0
    for sample in try LayoutSamples.all() + drawingSamples {
        for (built, prepared) in zip(
            try sample.layouts(style: style),
            try sample.layouts(style: style)
        ) {
            prepared.prepareForDrawing()
            let count = built.lines.count
            for lines in [0..<count, 1..<max(1, count - 1), max(0, count - 1)..<count + 2] {
                for scale in [CGFloat(1), 1.5, 2, 3] {
                    let builtRectangles = built.rectangles(lines: lines, scale: scale)
                    let preparedRectangles = prepared.rectangles(lines: lines, scale: scale)
                    #expect(
                        builtRectangles.count == preparedRectangles.count
                            && zip(builtRectangles, preparedRectangles).allSatisfy {
                                $0.kind == $1.kind && $0.frame == $1.frame && $0.color == $1.color
                            },
                        "\(sample.name), lines \(lines), \(scale)x"
                    )
                }
            }
            compared += 1
        }
    }
    #expect(compared > 60)
}

/// Samples that the drawing tests add to ``LayoutSamples/all()``.
let drawingSamples: [LayoutSample] = {
    let words: [TestInline] = [
        .text("Run "), .code("make test"), .text(" before "), .code("git push"),
        .text(". " + LayoutSamples.latin),
    ]
    let hebrew: [TestInline] = [
        .text("הריצו את "), .code("make test"), .text(" ואת "), .code("בדיקה"),
        .text(" לפני שאתם שולחים את השינוי."),
    ]
    return [
        LayoutSample(name: "code spans paragraph", document: TestDocument([.paragraph(words)])),
        LayoutSample(name: "code spans heading", document: TestDocument([.heading(3, words)])),
        LayoutSample(
            name: "code spans list item",
            document: TestDocument([.list(TestList(items: [(nil, [.paragraph(words)])]))])
        ),
        LayoutSample(
            name: "code spans quote",
            document: TestDocument([.quote([.paragraph(words)])])
        ),
        LayoutSample(
            name: "thematic breaks",
            document: TestDocument([
                .thematicBreak,
                .quote([.paragraph(words), .thematicBreak, .paragraph(hebrew)]),
                .list(TestList(items: [(nil, [.paragraph(words), .thematicBreak])])),
            ])
        ),
        LayoutSample(
            name: "right-to-left code spans",
            document: TestDocument([.paragraph(hebrew)])
        ),
        LayoutSample(
            name: "links inside Arabic ligatures",
            document: TestDocument([
                .paragraph([
                    .text("اكتب ل"), .link("https://example.com", [.text("أحمد")]),
                    .text(" عن "), .link("https://example.com", [.text("الأعمال ل")]),
                    .text("إنجاز العمل اليوم."),
                ])
            ])
        ),
        LayoutSample(
            name: "right-to-left nested list",
            document: TestDocument([
                .list(
                    TestList(items: [
                        (
                            nil,
                            [
                                .paragraph([.text("לחם טרי וגבינה")]),
                                .list(
                                    TestList(
                                        isOrdered: true,
                                        items: [
                                            (nil, [.paragraph([.text("גבינה לבנה")])]),
                                            (nil, [.paragraph([.text("גבינה צהובה")])]),
                                        ]
                                    )
                                ),
                            ]
                        )
                    ])
                )
            ])
        ),
        LayoutSample(
            name: "right-to-left lists in a quote",
            document: TestDocument([
                .quote([
                    .paragraph([.text("אל תשכחו לבדוק את מזג האוויר לפני היציאה.")]),
                    .list(
                        TestList(items: [
                            (nil, [.paragraph([.text("כובע שמש")])]),
                            (nil, [.paragraph([.text("מעיל קל")])]),
                        ])
                    ),
                    .list(
                        TestList(
                            isOrdered: true,
                            items: [(nil, [.paragraph([.text("לערב")])])]
                        )
                    ),
                ])
            ])
        ),
        LayoutSample(
            name: "mixed-direction code span with a mark",
            document: TestDocument([.paragraph([.text("one "), .code("جِ"), .text(" hi!")])])
        ),
        LayoutSample(
            name: "code span before a hard break",
            document: TestDocument([
                .paragraph([.code("make test"), .lineBreak, .text("Then push the branch.")])
            ])
        ),
        LayoutSample(
            name: "code span before a vertical tab in a heading",
            document: TestDocument([.heading(1, [.code("Run"), .text("\u{0B}")])])
        ),
        LayoutSample(
            name: "trailing line separator",
            document: TestDocument([.paragraph([.text("A line that ends at a separator\u{2028}")])])
        ),
        LayoutSample(
            name: "warning sign with a variation selector before a non-joiner",
            document: TestDocument([.paragraph([.text("Watch \u{26A0}\u{FE0F}\u{200C} out")])])
        ),
        LayoutSample(
            name: "half of a flag",
            document: TestDocument([.paragraph([.text("Flag \u{1F1E6}")])])
        ),
        LayoutSample(
            name: "keycap without its last character",
            document: TestDocument([.paragraph([.text("Step 1\u{FE0F} next")])])
        ),
    ] + listMarkerSamples + textDecorationSamples
}()

@MainActor
@Test(
    "Core Graphics draws the runs and rectangles of each sample as the block draws itself, whatever text matrix and drawing mode the context had, and restores its text matrix"
)
func coreGraphicsDrawsRunsLikeBlocks() throws {
    let style = LayoutStyle.standard(for: .standard)
    var checked = 0
    for sample in try LayoutSamples.all() + drawingSamples {
        for layout in try sample.layouts(style: style) {
            let lines = 0..<layout.lines.count
            let runs = layout.glyphRuns(lines: lines)
            let rectangles = layout.rectangles(lines: lines, scale: InkCanvas.scale)
            let expected = InkCanvas(layout)
            let textMatrix = CGAffineTransform(translationX: 25, y: 30)
            var restoredTextMatrix = CGAffineTransform.identity
            let drawn = InkCanvas(width: layout.width, height: layout.height) { context in
                context.textMatrix = textMatrix
                context.setTextDrawingMode(.invisible)
                UITraitCollection.standard.performAsCurrent {
                    GlyphRenderer.draw(runs, rectangles: rectangles, in: context)
                }
                restoredTextMatrix = context.textMatrix
            }
            #expect(restoredTextMatrix == textMatrix)
            let different = stride(from: 0, to: drawn.pixels.count, by: 4).count { start in
                (start..<start + 4).contains {
                    abs(Int(drawn.pixels[$0]) - Int(expected.pixels[$0])) > 2
                }
            }
            #expect(different == 0, "\(sample.name): \(different) pixels differ")
            checked += 1
        }
    }
    #expect(checked > 60)
}
