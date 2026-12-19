import Metal
import RorkMarkdown
import Testing
import UIKit

@TextRenderActor
@Test("The glyph renderer draws the runs and rectangles of each sample as TextKit draws the block")
func glyphRendererDrawsBlocksLikeTextKit() async throws {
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
    let style = LayoutStyle.standard(for: .standard)
    var checked = 0
    var backgrounds = 0
    var rules = 0
    for sample in try LayoutSamples.all() + drawingSamples {
        for layout in sample.layouts(style: style) {
            guard layout.isDrawableFromRuns else {
                continue
            }
            let lines = 0..<layout.lines.count
            let margin = InkCanvas.margin
            let runs = layout.glyphRuns(lines: lines).map { $0.offsetBy(dx: margin, dy: margin) }
            let rectangles = layout.rectangles(lines: lines).map { rectangle in
                TextRectangle(
                    kind: rectangle.kind,
                    frame: rectangle.frame.offsetBy(dx: margin, dy: margin),
                    color: rectangle.color
                )
            }
            backgrounds += rectangles.count { $0.kind == .background }
            rules += rectangles.count { $0.kind == .rule }
            let expected = InkCanvas(layout)
            let drawn = try drawRGBA(
                runs,
                rectangles: rectangles,
                width: expected.pixelWidth,
                height: expected.pixelHeight,
                renderer: renderer,
                queue: queue
            )
            var ink = 0
            var different = 0
            for start in stride(from: 0, to: drawn.count, by: 4) {
                guard max(drawn[start + 3], expected.pixels[start + 3]) >= InkCanvas.inkAlpha else {
                    continue
                }
                ink += 1
                let isDifferent = (start..<start + 4).contains {
                    abs(Int(drawn[$0]) - Int(expected.pixels[$0])) > 2
                }
                if isDifferent {
                    different += 1
                }
            }
            let allowance = allowedShareOfDifferentInk(sample.name)
            #expect(
                Double(different) <= allowance * Double(ink),
                "\(sample.name): \(different) of \(ink) ink pixels differ"
            )
            let region = largestRegionOfStrongDifferences(
                drawn,
                expected.pixels,
                width: expected.pixelWidth
            )
            #expect(
                region <= 4,
                "\(sample.name): \(region) adjacent pixels differ by more than 64 levels"
            )
            checked += 1
        }
    }
    #expect(checked > 60)
    #expect(backgrounds > 0)
    #expect(rules > 0)
}

@MainActor
@Test(
    "A block that runs cannot draw as TextKit does keeps its tiles"
)
func blocksThatRunsCannotDrawFallBack() throws {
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
        try LayoutSamples.all().filter {
            ["task list", "inline styles"].contains($0.name)
        } + [
            softHyphens, longWord, supplementary, isolateInQuote, reorderedLink,
            markAfterCodeSpan, markAfterCodeSpanInQuote,
        ] + outlinesFromEmojiFont
    #expect(samples.count == 14)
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

@Test(
    "Runs that the layout prepares in one pass equal the runs and rectangles that it builds for each request"
)
func preparedRunsMatchRunsBuiltForEachRequest() throws {
    let style = LayoutStyle.standard(for: .standard)
    var compared = 0
    for sample in try LayoutSamples.all() + drawingSamples {
        for (built, prepared) in zip(sample.layouts(style: style), sample.layouts(style: style)) {
            prepared.prepareGlyphRuns()
            #expect(prepared.isDrawableFromRuns == built.isDrawableFromRuns, "\(sample.name)")
            guard built.isDrawableFromRuns else {
                continue
            }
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
                let builtRectangles = built.rectangles(lines: lines)
                let preparedRectangles = prepared.rectangles(lines: lines)
                #expect(
                    builtRectangles.count == preparedRectangles.count
                        && zip(builtRectangles, preparedRectangles).allSatisfy {
                            $0.kind == $1.kind && $0.frame == $1.frame && $0.color == $1.color
                        },
                    "\(sample.name), lines \(lines)"
                )
            }
            compared += 1
        }
    }
    #expect(compared > 60)
}

/// Returns the number of pixels in the largest group of adjacent pixels that each differ by more
/// than 64 levels in some channel.
///
/// A missing or misplaced glyph leaves such a group, and anti-aliasing does not. Without this
/// check, a missing letter in a long sample in a script with an allowance can pass.
private func largestRegionOfStrongDifferences(
    _ drawn: [UInt8],
    _ expected: [UInt8],
    width: Int
) -> Int {
    let count = drawn.count / 4
    var isStrong = (0..<count).map { pixel in
        (pixel * 4..<pixel * 4 + 4).contains { abs(Int(drawn[$0]) - Int(expected[$0])) > 64 }
    }
    var largest = 0
    var stack: [Int] = []
    for seed in 0..<count where isStrong[seed] {
        isStrong[seed] = false
        stack.append(seed)
        var size = 0
        while let pixel = stack.popLast() {
            size += 1
            let x = pixel % width
            let neighbors = [
                x > 0 ? pixel - 1 : nil,
                x < width - 1 ? pixel + 1 : nil,
                pixel >= width ? pixel - width : nil,
                pixel + width < count ? pixel + width : nil,
            ]
            for case let neighbor? in neighbors where isStrong[neighbor] {
                isStrong[neighbor] = false
                stack.append(neighbor)
            }
        }
        largest = max(largest, size)
    }
    return largest
}

/// Returns the share of ink pixels that may differ by more than two levels in some channel.
///
/// Text in Devanagari, Arabic and Persian differs from TextKit's drawing in up to 2.6% of ink
/// pixels by more than one level, and by up to 62 levels (iOS 27.2 simulator, 2026-12-16).
private func allowedShareOfDifferentInk(_ name: String) -> Double {
    let scripts = ["devanagari", "arabic", "persian", "mixed-direction"]
    return scripts.contains { name.hasPrefix($0) } ? 0.03 : 0
}

private let drawingSamples: [LayoutSample] = {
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
            name: "right-to-left code spans",
            document: TestDocument([.paragraph(hebrew)])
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
    ]
}()

/// Draws runs and rectangles at the scale of ``InkCanvas`` and returns premultiplied RGBA
/// pixels from the top row down.
@TextRenderActor
private func drawRGBA(
    _ runs: [GlyphRun],
    rectangles: [TextRectangle],
    width: Int,
    height: Int,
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
    UITraitCollection.standard.performAsCurrent {
        renderer.render(
            runs,
            rectangles: rectangles,
            viewportSize: CGSize(
                width: CGFloat(width) / InkCanvas.scale,
                height: CGFloat(height) / InkCanvas.scale
            ),
            scale: InkCanvas.scale,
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
            let rectangles = layout.rectangles(lines: lines)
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
