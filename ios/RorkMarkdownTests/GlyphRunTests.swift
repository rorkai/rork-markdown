import CoreText
import Metal
import RorkMarkdown
import Testing
import UIKit

@TextRenderActor
@Test(
    "The glyph renderer draws the runs and rectangles of each sample as TextKit draws the block, at 2x and 3x",
    arguments: [CGFloat(2), CGFloat(3)]
)
func glyphRendererDrawsBlocksLikeTextKit(scale: CGFloat) async throws {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let fontInstances = FontInstances()
    let renderer = try await GlyphRenderer(
        device: device,
        colorPixelFormat: .bgra8Unorm,
        sampleCount: 1,
        atlas: GlyphAtlas(
            device: device,
            cache: GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: 16 << 20)
        ),
        fontInstances: fontInstances
    )
    let queue = try #require(device.makeCommandQueue())
    let traits = UITraitCollection.standard.replacing(UITraitDisplayScale.self, value: scale)
    let style = LayoutStyle.standard(for: traits)
    var checked = 0
    var backgrounds = 0
    var rules = 0
    for sample in try LayoutSamples.all() + drawingSamples {
        for layout in sample.layouts(style: style) {
            guard layout.isDrawableFromRuns else {
                continue
            }
            let (different, rectangles) = try metalPixelsDiffering(
                layout,
                from: InkCanvas(layout, traits: traits, scale: scale),
                traits: traits,
                renderer: renderer,
                queue: queue
            )
            backgrounds += rectangles.count { $0.kind == .background }
            rules += rectangles.count { $0.kind == .rule }
            #expect(different == 0, "\(sample.name): \(different) pixels differ")
            checked += 1
        }
    }
    #expect(checked > 60)
    #expect(backgrounds > 0)
    #expect(rules > 0)
}

@TextRenderActor
@Test(
    "The glyph renderer draws the runs and rectangles of each block that the core lays out as the core draws the block with Core Graphics, at 2x and 3x",
    arguments: [CGFloat(2), CGFloat(3)]
)
func glyphRendererDrawsCoreBlocksLikeCoreGraphics(scale: CGFloat) async throws {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let fontInstances = FontInstances()
    let renderer = try await GlyphRenderer(
        device: device,
        colorPixelFormat: .bgra8Unorm,
        sampleCount: 1,
        atlas: GlyphAtlas(
            device: device,
            cache: GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: 16 << 20)
        ),
        fontInstances: fontInstances
    )
    let queue = try #require(device.makeCommandQueue())
    let traits = UITraitCollection.standard.replacing(UITraitDisplayScale.self, value: scale)
    var style = LayoutStyle.standard(for: traits)
    style.link.isUnderlined = true
    let fonts = try CoreFontState()
    var checked = 0
    for sample in try LayoutSamples.all() + drawingSamples {
        let source = SourceSpan(sample.document.source)
        for (index, block) in sample.document.blocks.enumerated() {
            guard
                let layout = try CoreBlockLayout(
                    block: block,
                    source: source,
                    style: style,
                    width: LayoutSample.width,
                    fonts: fonts
                ),
                layout.isDrawableFromRuns
            else {
                continue
            }
            let expected = InkCanvas(width: layout.width, height: layout.height, scale: scale) {
                context in
                layout.draw(lines: layout.lines.indices, in: context, for: traits)
            }
            let different = try metalPixelsDiffering(
                layout,
                from: expected,
                traits: traits,
                renderer: renderer,
                queue: queue
            ).count
            #expect(different == 0, "\(sample.name) block \(index): \(different) pixels differ")
            checked += 1
        }
    }
    #expect(checked > 90)
}

@TextRenderActor
@Test(
    "The glyph renderer draws a glyph whose bitmap is wider than 1,024 pixels as TextKit draws it, at 3x"
)
func glyphRendererDrawsGlyphsWiderThan1024Pixels() async throws {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let fontInstances = FontInstances()
    let renderer = try await GlyphRenderer(
        device: device,
        colorPixelFormat: .bgra8Unorm,
        sampleCount: 1,
        atlas: GlyphAtlas(
            device: device,
            cache: GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: 16 << 20)
        ),
        fontInstances: fontInstances
    )
    let queue = try #require(device.makeCommandQueue())
    let scale: CGFloat = 3
    let traits = UITraitCollection.standard.replacing(UITraitDisplayScale.self, value: scale)
    var style = LayoutStyle.standard(for: traits)
    style.headings[0].font = try #require(UIFont(name: "STIXTwoMath-Regular", size: 220))
    let sample = LayoutSample(
        name: "integral heading",
        document: TestDocument([.heading(1, [.text("\u{2A0C}")])])
    )
    let layout = try #require(sample.layouts(style: style).first)
    layout.prepareGlyphRuns()
    try #require(layout.isDrawableFromRuns)
    let ink = try #require(layout.largestGlyphInk)
    #expect(ink.width * scale > 1_024)
    #expect(ink.fitsAtlas(atScale: scale))
    let different = try metalPixelsDiffering(
        layout,
        from: InkCanvas(layout, traits: traits, scale: scale),
        traits: traits,
        renderer: renderer,
        queue: queue
    ).count
    #expect(different == 0)
}

/// Draws the runs and rectangles of a layout with the glyph renderer at the scale of a drawing of
/// the block.
///
/// - Returns: How many pixels differ from the drawing by more than two levels in some channel,
///   and the layout's rectangles offset by the drawing's margin.
@TextRenderActor
private func metalPixelsDiffering(
    _ layout: some UnitLayout,
    from expected: InkCanvas,
    traits: UITraitCollection,
    renderer: GlyphRenderer,
    queue: any MTLCommandQueue
) throws -> (count: Int, rectangles: [TextRectangle]) {
    let lines = 0..<layout.lines.count
    let margin = InkCanvas.margin
    let runs = layout.glyphRuns(lines: lines).map { $0.offsetBy(dx: margin, dy: margin) }
    let rectangles = layout.rectangles(lines: lines, scale: expected.scale).map { rectangle in
        TextRectangle(
            kind: rectangle.kind,
            frame: rectangle.frame.offsetBy(dx: margin, dy: margin),
            color: rectangle.color
        )
    }
    let drawn = try drawRGBA(
        runs,
        rectangles: rectangles,
        width: expected.pixelWidth,
        height: expected.pixelHeight,
        scale: expected.scale,
        traits: traits,
        renderer: renderer,
        queue: queue
    )
    return (pixelsDiffering(drawn, expected.pixels, width: expected.pixelWidth), rectangles)
}

@TextRenderActor
@Test(
    "Overlapping glyphs of a run draw as Core Graphics draws the run, merged in a font that it merges them in and blended in one that it blends them in, on one atlas page or several, whatever runs come first",
    arguments: [CGFloat(2), CGFloat(3)]
)
func overlappingGlyphsDrawLikeCoreGraphics(scale: CGFloat) async throws {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let queue = try #require(device.makeCommandQueue())
    let merging = try #require(UIFont(name: "ArialMT", size: 40))
    let blending = try #require(UIFont(name: "Helvetica", size: 40))
    func glyphs(of text: String, in font: UIFont) -> [CGGlyph] {
        let characters = Array(text.utf16)
        var glyphs = [CGGlyph](repeating: 0, count: characters.count)
        CTFontGetGlyphsForCharacters(font as CTFont, characters, &glyphs, characters.count)
        return glyphs
    }
    let stackHeight = GlyphRenderer.overlapLimit + 3
    var runs: [GlyphRun] = []
    for (row, font) in [merging, blending].enumerated() {
        let top = 50.3 + 100 * CGFloat(row)
        let letters = glyphs(of: "Wmoxe", in: font)
        runs.append(
            GlyphRun(
                font: font,
                glyphs: letters,
                positions: letters.indices.map { CGPoint(x: 10 + 13 * CGFloat($0), y: top) },
                color: UIColor.red.withAlphaComponent(0.6)
            )
        )
        runs.append(
            GlyphRun(
                font: font,
                glyphs: letters.reversed(),
                positions: letters.indices.map {
                    CGPoint(x: 10.4 + 11 * CGFloat($0), y: top + 50.3)
                },
                color: .blue
            )
        )
    }
    runs.append(
        GlyphRun(
            font: merging,
            glyphs: Array(repeating: glyphs(of: "o", in: merging)[0], count: stackHeight),
            positions: Array(repeating: CGPoint(x: 150.2, y: 100.6), count: stackHeight),
            color: UIColor.green.withAlphaComponent(0.5)
        )
    )
    let system = UIFont.systemFont(ofSize: 17)
    let translucent = UIColor.black.withAlphaComponent(0.6)
    runs.append(
        GlyphRun(
            font: system,
            glyphs: glyphs(of: "_a", in: system),
            positions: [CGPoint(x: 110.3, y: 30.3), CGPoint(x: 125.3, y: 30.3)],
            color: translucent
        )
    )
    runs.append(
        GlyphRun(
            font: system,
            glyphs: glyphs(of: "a\u{0338}b", in: system),
            positions: [
                CGPoint(x: 110.3, y: 60.3), CGPoint(x: 110.3, y: 60.3), CGPoint(x: 120.3, y: 60.3),
            ],
            color: translucent
        )
    )
    let joining = try #require(UIFont(name: "AlNile", size: 13))
    runs.append(
        GlyphRun(
            font: joining,
            glyphs: glyphs(of: "\u{0640}\u{0640}\u{0640}", in: joining),
            positions: (0..<3).map { CGPoint(x: 100.3 + 2 * CGFloat($0), y: 85.3) },
            color: translucent
        )
    )
    let expected = InkCanvas(width: 200, height: 200, scale: scale) { context in
        UITraitCollection.standard.performAsCurrent {
            GlyphRenderer.draw(runs, in: context)
        }
    }
    let separate = InkCanvas(width: 200, height: 200, scale: scale) { context in
        UITraitCollection.standard.performAsCurrent {
            GlyphRenderer.draw(
                runs.flatMap { run in
                    zip(run.glyphs, run.positions).map {
                        GlyphRun(font: run.font, glyphs: [$0], positions: [$1], color: run.color)
                    }
                },
                in: context
            )
        }
    }
    let width = expected.pixelWidth
    #expect(pixelsDiffering(separate.pixels, expected.pixels, width: width) > 0)
    for pageSide in [512, 16] {
        let fontInstances = FontInstances()
        let renderer = try await GlyphRenderer(
            device: device,
            colorPixelFormat: .bgra8Unorm,
            sampleCount: 1,
            atlas: GlyphAtlas(
                device: device,
                cache: GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: 16 << 20),
                pageSide: pageSide
            ),
            fontInstances: fontInstances
        )
        let margin = InkCanvas.margin
        let drawn = try drawRGBA(
            runs.map { $0.offsetBy(dx: margin, dy: margin) },
            rectangles: [],
            width: width,
            height: expected.pixelHeight,
            scale: scale,
            renderer: renderer,
            queue: queue
        )
        let different = pixelsDiffering(drawn, expected.pixels, width: width)
        #expect(different == 0, "\(different) pixels differ with pages of \(pageSide) pixels")
    }
}

@MainActor
@Test(
    "A block that runs cannot draw as TextKit does keeps its tiles"
)
func blocksThatRunsCannotDrawFallBack() {
    let style = LayoutStyle.standard(for: .standard)
    let words = Array(repeating: "Dinner\u{00AD}time", count: 12).joined()
    let softHyphens = LayoutSample(
        name: "soft hyphens",
        document: TestDocument([.paragraph([.text(words)])])
    )
    let longWord = LayoutSample(
        name: "word longer than a line",
        document: TestDocument([
            .paragraph([.text(String(repeating: "internationalization", count: 3) + " ends.")])
        ])
    )
    let supplementary = LayoutSample(
        name: "word with supplementary letters longer than a line",
        document: TestDocument([
            .paragraph([.text(String(repeating: "tim\u{1D41E}line", count: 6) + " ends.")])
        ])
    )
    let reorderedLink = LayoutSample(
        name: "link after digits and a right-to-left mark",
        document: TestDocument([
            .paragraph([
                .text("123\u{200F}"),
                .link("https://example.com", [.text("shop")]),
                .text(" and then enough words follow so that the paragraph wraps onto a new line."),
            ])
        ])
    )
    let markAfterCodeSpan = LayoutSample(
        name: "code span before a right-to-left mark in a heading",
        document: TestDocument([.heading(2, [.code("Run"), .text("\u{200F}")])])
    )
    let markAfterCodeSpanInQuote = LayoutSample(
        name: "code span before a right-to-left mark in a heading in a quote",
        document: TestDocument([.quote([.heading(1, [.code("Run"), .text("\u{200F}")])])])
    )
    let isolateInQuote = LayoutSample(
        name: "directional isolate in a quote",
        document: TestDocument([.quote([.paragraph([.text("abc שלום\u{2066}site\u{2069}")])])])
    )
    let outlinesFromEmojiFont = [
        ("half of a flag", "Flag \u{1F1E6} next"),
        ("two regional indicators that form no flag", "Pair \u{1F1E6}\u{1F1E6} next"),
        ("digit with a variation selector and no keycap mark", "Step 1\u{FE0F} next"),
        ("number sign with a variation selector", "Tag #\u{FE0F} next"),
        ("female sign before a joiner", "Run \u{2640}\u{200D} next"),
    ].map { name, text in
        LayoutSample(name: name, document: TestDocument([.paragraph([.text(text)])]))
    }
    let samples =
        [
            softHyphens, longWord, supplementary, isolateInQuote, reorderedLink,
            markAfterCodeSpan, markAfterCodeSpanInQuote,
        ] + outlinesFromEmojiFont
    #expect(samples.count == 12)
    for sample in samples {
        #expect(
            sample.layouts(style: style).allSatisfy { !$0.isDrawableFromRuns },
            "\(sample.name)"
        )
        #expect(
            sample.layouts(style: style).allSatisfy {
                $0.prepareGlyphRuns()
                return !$0.isDrawableFromRuns
            },
            "\(sample.name) with prepared runs"
        )
    }
}

@MainActor
@Test("A block with emoji draws from runs, with or without prepared runs")
func blocksWithEmojiDrawFromRuns() throws {
    let style = LayoutStyle.standard(for: .standard)
    let names = [
        "emoji paragraph", "emoji heading", "emoji list item before another", "emoji quote",
        "warning sign with a variation selector before a non-joiner",
    ]
    let samples = try (LayoutSamples.all() + drawingSamples).filter { names.contains($0.name) }
    #expect(samples.count == names.count)
    for sample in samples {
        #expect(sample.layouts(style: style).allSatisfy { $0.isDrawableFromRuns }, "\(sample.name)")
        #expect(
            sample.layouts(style: style).allSatisfy {
                $0.prepareGlyphRuns()
                return $0.isDrawableFromRuns
            },
            "\(sample.name) with prepared runs"
        )
    }
}

@TextRenderActor
@Test(
    "Task boxes and bullets draw from runs as the tiles draw them at each text size, at 2x and 3x, in light and dark"
)
func listMarkersDrawLikeTiles() async throws {
    let samples = try LayoutSamples.all().filter { $0.name == "task list" } + listMarkerSamples
    let kinds = try await expectDrawingLikeTiles(samples) { LayoutStyle.standard(for: $0) }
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

@TextRenderActor
@Test(
    "Strikethroughs and underlines draw from runs as the tiles draw them at each text size, at 2x and 3x, in light and dark"
)
func textDecorationsDrawLikeTiles() async throws {
    let kinds = try await expectDrawingLikeTiles(textDecorationSamples) { traits in
        var style = LayoutStyle.standard(for: traits)
        style.link.isUnderlined = true
        return style
    }
    #expect(kinds.contains(.strikethrough))
    #expect(kinds.contains(.underline))
}

/// Expects each layout of some samples to draw from runs, and Metal and Core Graphics to draw
/// its runs and rectangles as its tiles draw it, at each text size, at 2x and 3x, in light and
/// dark.
///
/// The layouts in dark draw from prepared runs, so both ways of getting the runs are compared.
///
/// - Parameters:
///   - samples: The samples to lay out.
///   - style: The style to lay out with for some traits.
/// - Returns: The kinds of the rectangles that were drawn.
/// - Throws: An error when the device has no Metal or the renderer cannot draw a sample.
@TextRenderActor
private func expectDrawingLikeTiles(
    _ samples: [LayoutSample],
    style: (UITraitCollection) -> LayoutStyle
) async throws -> [TextRectangle.Kind] {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let fontInstances = FontInstances()
    let renderer = try await GlyphRenderer(
        device: device,
        colorPixelFormat: .bgra8Unorm,
        sampleCount: 1,
        atlas: GlyphAtlas(
            device: device,
            cache: GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: 16 << 20)
        ),
        fontInstances: fontInstances
    )
    let queue = try #require(device.makeCommandQueue())
    var kinds: [TextRectangle.Kind] = []
    for size in TextSize.allCases {
        for scale in [2, 3] as [CGFloat] {
            for appearance in [UIUserInterfaceStyle.light, .dark] {
                let traits = UITraitCollection.traits(appearance, size.category)
                    .replacing(UITraitDisplayScale.self, value: scale)
                let style = style(traits)
                for sample in samples {
                    let name = "\(sample.name), \(size), \(scale)x, \(traits.userInterfaceStyle)"
                    for layout in sample.layouts(style: style) {
                        if appearance == .dark {
                            layout.prepareGlyphRuns()
                        }
                        #expect(layout.isDrawableFromRuns, "\(name)")
                        let lines = 0..<layout.lines.count
                        let runs = layout.glyphRuns(lines: lines)
                        let rectangles = layout.rectangles(lines: lines, scale: scale)
                        kinds += rectangles.map(\.kind)
                        let expected = InkCanvas(layout, traits: traits, scale: scale)
                        let margin = InkCanvas.margin
                        let drawn = try drawRGBA(
                            runs.map { $0.offsetBy(dx: margin, dy: margin) },
                            rectangles: rectangles.map { rectangle in
                                var rectangle = rectangle
                                rectangle.frame = rectangle.frame.offsetBy(dx: margin, dy: margin)
                                return rectangle
                            },
                            width: expected.pixelWidth,
                            height: expected.pixelHeight,
                            scale: scale,
                            traits: traits,
                            renderer: renderer,
                            queue: queue
                        )
                        let snapshot = InkCanvas(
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
                            pixelsDiffering(drawn, expected.pixels, width: width) == 0,
                            "Metal, \(name)"
                        )
                        #expect(
                            pixelsDiffering(snapshot.pixels, expected.pixels, width: width) == 0,
                            "Core Graphics, \(name)"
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
@Test("A paragraph longer than the limit draws from runs only if the layout prepares them")
func longParagraphDrawsFromPreparedRuns() {
    let style = LayoutStyle.standard(for: .standard)
    let longParagraph = LayoutSample(
        name: "paragraph longer than the limit",
        document: TestDocument([
            .paragraph([
                .text(
                    String(repeating: LayoutSamples.latin + " ", count: 20)
                        .prefix(BlockLayout.maximumLengthDrawnFromRuns + 1)
                        .description
                )
            ])
        ])
    )
    #expect(longParagraph.layouts(style: style).allSatisfy { !$0.isDrawableFromRuns })
    #expect(
        longParagraph.layouts(style: style).allSatisfy {
            $0.prepareGlyphRuns()
            return $0.isDrawableFromRuns && !$0.glyphRuns(lines: 0..<$0.lines.count).isEmpty
        }
    )
}

@MainActor
@Test("Prepared runs of a paragraph over 10,240 UTF-16 code units put glyphs where TextKit does")
func preparedRunsOfAVeryLongParagraphMatchTextKit() throws {
    let style = LayoutStyle.standard(for: .standard)
    let sample = LayoutSample(
        name: "paragraph over 10,240 UTF-16 code units",
        document: TestDocument([.paragraph([.text(String(repeating: "To ", count: 5_000) + "To")])])
    )
    let layout = try #require(sample.layouts(style: style).first)
    layout.prepareGlyphRuns()
    try #require(layout.isDrawableFromRuns)
    let run = try #require(layout.glyphRuns(lines: 0..<1).first)
    try #require(run.positions.count > 30)
    let drawn = run.positions[30].x - run.positions[0].x
    let laidOut = layout.caretRect(at: 30).minX - layout.caretRect(at: 0).minX

    #expect(abs(drawn - laidOut) < 0.5)
}

@TextRenderActor
@Test(
    "The ink that a layout measures holds the ink of its glyph bitmaps and rectangles at each text size, at 1x, 2x and 3x"
)
func measuredInkHoldsDrawnInk() async throws {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let fontInstances = FontInstances()
    let renderer = try await GlyphRenderer(
        device: device,
        colorPixelFormat: .bgra8Unorm,
        sampleCount: 1,
        atlas: GlyphAtlas(
            device: device,
            cache: GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: 16 << 20)
        ),
        fontInstances: fontInstances
    )
    let samples = try LayoutSamples.all() + drawingSamples
    var checked = 0
    for size in TextSize.allCases {
        var style = size.style
        style.link.isUnderlined = true
        for sample in samples {
            for layout in sample.layouts(style: style) where layout.isDrawableFromRuns {
                let lines = 0..<layout.lines.count
                for scale: CGFloat in [1, 2, 3] {
                    guard
                        let drawn = renderer.horizontalInkExtent(
                            of: layout.glyphRuns(lines: lines),
                            rectangles: layout.rectangles(lines: lines, scale: scale),
                            scale: scale
                        )
                    else {
                        continue
                    }
                    let measured = try #require(layout.horizontalInkExtent, "\(sample.name)")
                    #expect(
                        measured.lowerBound <= drawn.lowerBound
                            && drawn.upperBound <= measured.upperBound,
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
    "A layout finds the lines that draw into a band as a walk over every line finds them, in TextKit 2 with and without prepared runs and in the core"
)
func linesDrawingIntoABandMatchAWalkOverEveryLine() throws {
    let style = TextSize.standard.style
    let fonts = try CoreFontState()
    let separators = [
        "A line that ends at a separator\u{2028}",
        "\u{2028}",
        "Two\u{2028}\u{2028}separators",
        "Lines\u{2028}\u{2028}\u{2028}",
    ].map {
        LayoutSample(name: $0.debugDescription, document: TestDocument([.paragraph([.text($0)])]))
    }
    var layouts: [(name: String, layout: any UnitLayout)] = []
    for sample in try LayoutSamples.all() + drawingSamples + separators {
        let source = SourceSpan(sample.document.source)
        for (index, block) in sample.document.blocks.enumerated() {
            let name = "\(sample.name) block \(index)"
            let prepared = BlockLayout(
                block: block,
                source: source,
                style: style,
                width: LayoutSample.width
            )
            prepared.prepareGlyphRuns()
            layouts.append(
                (
                    name,
                    BlockLayout(
                        block: block,
                        source: source,
                        style: style,
                        width: LayoutSample.width
                    )
                )
            )
            layouts.append(("\(name) with prepared runs", prepared))
            if let core = try CoreBlockLayout(
                block: block,
                source: source,
                style: style,
                width: LayoutSample.width,
                fonts: fonts
            ) {
                layouts.append(("\(name) in the core", core))
            }
        }
    }
    var bands = 0
    for (name, layout) in layouts {
        let heights = layout.lines.indices.map {
            (top: layout.top(ofLines: $0..<$0 + 1), bottom: layout.bottom(ofLines: $0..<$0 + 1))
        }
        for unitTop: CGFloat in [0, 0.1, 333.3, 1_687.6] {
            var edges = Array(
                stride(from: unitTop - 240, through: unitTop + layout.height + 16, by: 16)
            )
            for line in heights {
                edges += [unitTop + line.top, unitTop + line.bottom]
            }
            for edge in edges {
                for band in [edge - 224..<edge, edge..<edge + 224, edge..<edge + 16] {
                    let drawing = heights.indices.filter {
                        unitTop + heights[$0].bottom > band.lowerBound
                            && unitTop + heights[$0].top < band.upperBound
                    }
                    let found = layout.lineIndices(drawingIn: band, placedAt: unitTop)
                    if let first = drawing.first, let last = drawing.last {
                        #expect(
                            found == RangeSet(first..<last + 1),
                            "\(name) at \(unitTop) in \(band)"
                        )
                    } else {
                        #expect(found.isEmpty, "\(name) at \(unitTop) in \(band)")
                    }
                    bands += 1
                }
            }
        }
    }
    #expect(bands > 100_000)
}

@Test(
    "Line heights that reach above earlier lines and below later ones find the lines that draw into a band as a walk over every line finds them"
)
func lineDrawingHeightsMatchAWalkWhenInkCrossesLines() {
    let tops: [CGFloat] = [0, 10, -50, 30, 40, 60, 55, 200, 90]
    let bottoms: [CGFloat] = [10, 20, 30, 300, 50, 70, 65, 210, 100]
    let heights = LineDrawingHeights(tops: tops, bottoms: bottoms)
    for unitTop: CGFloat in [0, 1_687.6] {
        for start in stride(from: unitTop - 80, through: unitTop + 320, by: 4) {
            for height: CGFloat in [1, 8, 40] {
                let band = start..<start + height
                let drawing = tops.indices.filter {
                    unitTop + bottoms[$0] > band.lowerBound && unitTop + tops[$0] < band.upperBound
                }
                let found = heights.lines(drawingIn: band, placedAt: unitTop)
                if let first = drawing.first, let last = drawing.last {
                    #expect(found == first..<last + 1, "\(unitTop) \(band)")
                } else {
                    #expect(found.isEmpty, "\(unitTop) \(band)")
                }
            }
        }
    }
}

@Test(
    "The ink that a layout measures holds the strikethrough of text in a font that mirrors glyphs"
)
func measuredInkHoldsMirroredStrikethrough() throws {
    var matrix = CGAffineTransform(scaleX: -1, y: 1)
    var style = LayoutStyle.standard(for: .standard)
    style.body.font = CTFontCreateWithName("Helvetica" as CFString, 26, &matrix) as UIFont
    let document = TestDocument([.paragraph([.strikethrough([.text("a word")])])])
    let block = try #require(document.blocks.first)
    let layout = BlockLayout(
        block: block,
        source: SourceSpan(document.source),
        style: style,
        width: LayoutSample.width
    )
    layout.prepareGlyphRuns()
    let ink = try #require(layout.horizontalInkExtent)
    let frames = layout.rectangles(lines: 0..<layout.lines.count, scale: 2).map(\.frame)
    #expect(!frames.isEmpty)
    for frame in frames {
        #expect(ink.lowerBound <= frame.minX && frame.maxX <= ink.upperBound, "\(frame)")
    }
}

@Test(
    "Runs that the layout prepares in one pass equal the runs and rectangles that it builds for each request, with underlined links at 1x, 1.5x, 2x and 3x"
)
func preparedRunsMatchRunsBuiltForEachRequest() throws {
    var style = LayoutStyle.standard(for: .standard)
    style.link.isUnderlined = true
    var compared = 0
    for sample in try LayoutSamples.all() + drawingSamples {
        for (built, prepared) in zip(sample.layouts(style: style), sample.layouts(style: style)) {
            prepared.prepareGlyphRuns()
            #expect(prepared.isDrawableFromRuns == built.isDrawableFromRuns, "\(sample.name)")
            guard built.isDrawableFromRuns else {
                continue
            }
            #expect(prepared.horizontalInkExtent == built.horizontalInkExtent, "\(sample.name)")
            let count = built.lines.count
            for lines in [0..<count, 1..<max(1, count - 1), max(0, count - 1)..<count + 2] {
                let builtRuns = built.glyphRuns(lines: lines)
                let preparedRuns = prepared.glyphRuns(lines: lines)
                #expect(
                    builtRuns.count == preparedRuns.count
                        && zip(builtRuns, preparedRuns).allSatisfy {
                            $0.font == $1.font && $0.glyphs == $1.glyphs
                                && $0.positions == $1.positions && $0.color == $1.color
                        },
                    "\(sample.name), lines \(lines)"
                )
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

/// Samples that the drawing tests of both layouts add to ``LayoutSamples/all()``.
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
    ] + listMarkerSamples + textDecorationSamples
}()

/// Draws runs and rectangles with the renderer and returns premultiplied RGBA pixels from the top
/// row down.
@TextRenderActor
private func drawRGBA(
    _ runs: [GlyphRun],
    rectangles: [TextRectangle],
    width: Int,
    height: Int,
    scale: CGFloat = InkCanvas.scale,
    traits: UITraitCollection = .standard,
    renderer: GlyphRenderer,
    queue: any MTLCommandQueue
) throws -> [UInt8] {
    let descriptor = MTLTextureDescriptor.texture2DDescriptor(
        pixelFormat: .bgra8Unorm,
        width: width,
        height: height,
        mipmapped: false
    )
    descriptor.usage = [.renderTarget]
    descriptor.storageMode = .shared
    let texture = try #require(queue.device.makeTexture(descriptor: descriptor))
    let commandBuffer = try #require(queue.makeCommandBuffer())
    let pass = MTLRenderPassDescriptor()
    pass.colorAttachments[0].texture = texture
    pass.colorAttachments[0].loadAction = .clear
    pass.colorAttachments[0].clearColor = MTLClearColor(red: 0, green: 0, blue: 0, alpha: 0)
    pass.colorAttachments[0].storeAction = .store
    let encoder = try #require(commandBuffer.makeRenderCommandEncoder(descriptor: pass))
    traits.performAsCurrent {
        renderer.render(
            runs,
            rectangles: rectangles,
            viewportSize: CGSize(width: CGFloat(width) / scale, height: CGFloat(height) / scale),
            scale: scale,
            commandBuffer: commandBuffer,
            turn: 1,
            renderCommandEncoder: encoder
        )
    }
    encoder.endEncoding()
    commitAndWait(commandBuffer)
    var pixels = [UInt8](repeating: 0, count: width * height * 4)
    texture.getBytes(
        &pixels,
        bytesPerRow: width * 4,
        from: MTLRegionMake2D(0, 0, width, height),
        mipmapLevel: 0
    )
    for start in stride(from: 0, to: pixels.count, by: 4) {
        pixels.swapAt(start, start + 2)
    }
    return pixels
}

private func commitAndWait(_ commandBuffer: any MTLCommandBuffer) {
    commandBuffer.commit()
    commandBuffer.waitUntilCompleted()
}

@MainActor
@Test(
    "Core Graphics draws the runs and rectangles of each sample as TextKit draws the block, whatever text matrix and drawing mode the context had, and restores its text matrix"
)
func coreGraphicsDrawsBlocksLikeTextKit() throws {
    let style = LayoutStyle.standard(for: .standard)
    var checked = 0
    for sample in try LayoutSamples.all() + drawingSamples {
        for layout in sample.layouts(style: style) where layout.isDrawableFromRuns {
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
