import CoreGraphics
import CoreText
import RorkMarkdown
import Testing
import UIKit

@Test(
    "A glyph's bitmap copied to its origin pixel matches Core Text drawing the glyph in place",
    arguments: [CGFloat(2), CGFloat(3)]
)
func bitmapMatchesDrawingInPlace(scale: CGFloat) throws {
    var threeQuarters = CGAffineTransform(scaleX: 0.75, y: 0.75)
    var slanted = CGAffineTransform(a: 1, b: 0, c: 0.25, d: 1, tx: 0, ty: 0)
    var tilted = CGAffineTransform(a: 1, b: 0.25, c: 0, d: 1, tx: 0, ty: 0)
    let samples: [(CTFont, String)] = [
        (UIFont.systemFont(ofSize: 17) as CTFont, "agW"),
        (UIFont.italicSystemFont(ofSize: 15.5) as CTFont, "fy"),
        (UIFont.preferredFont(forTextStyle: .caption2) as CTFont, "ag"),
        (UIFont.systemFont(ofSize: 5) as CTFont, "ag"),
        (CTFontCreateWithName("Helvetica" as CFString, 11, &threeQuarters), "a"),
        (CTFontCreateWithName("Helvetica" as CFString, 11, &slanted), "a"),
        (CTFontCreateWithName("Helvetica" as CFString, 17, &tilted), "a"),
        (CTFontCreateWithName("ArialMT" as CFString, 36, nil), "ŉ"),
        (CTFontCreateWithName("Zapfino" as CFString, 20, nil), "ţ"),
        (CTFontCreateWithName("PingFangSC-Regular" as CFString, 17, nil), "文字"),
        (CTFontCreateWithName("AppleColorEmoji" as CFString, 20.5, nil), "😀🚀"),
        (CTFontCreateWithName("AppleColorEmoji" as CFString, 10, nil), "😀"),
        (CTFontCreateWithName("AppleColorEmoji" as CFString, 25, nil), "😀"),
        (CTFontCreateWithName("AppleColorEmoji" as CFString, 17, &threeQuarters), "😀"),
        (CTFontCreateWithName("AppleColorEmoji" as CFString, 17, &slanted), "😀"),
        (CTFontCreateWithName("Helvetica" as CFString, 96, nil), "."),
    ]
    let left = 30 * scale
    let baseline = 60 * scale
    let fractions: [CGFloat] = (0..<16).map { (CGFloat($0) + 0.5) / 16 }
    let edgesX: [CGFloat] = [1 / 3, 2 / 3, 0.4995, 0.9995]
    let edgesY: [CGFloat] = [0.0005, 0.5, 0.9995]
    var origins: [CGPoint] = []
    for fraction in fractions {
        origins.append(CGPoint(x: left + fraction, y: baseline + 1.3))
        origins.append(CGPoint(x: left + 1.6, y: baseline + fraction))
    }
    for edge in edgesX {
        origins.append(CGPoint(x: left + edge, y: baseline + 1.3))
    }
    for edge in edgesY {
        origins.append(CGPoint(x: left + 1.6, y: baseline + edge))
    }
    for (font, text) in samples {
        let count = GlyphRasterizer.numberOfSubpixelPositions(for: font, scale: scale)
        for glyph in glyphs(of: text, in: font) {
            let isColor = GlyphRasterizer.isColorGlyph(glyph, in: font)
            for pixel in origins {
                let point = CGPoint(x: pixel.x / scale, y: pixel.y / scale)
                let position =
                    isColor
                    ? 0
                    : GlyphRasterizer.subpixelPosition(
                        forOriginAt: pixel.x,
                        numberOfPositions: count
                    )
                let bitmap = try #require(
                    GlyphRasterizer.bitmap(
                        of: glyph,
                        in: font,
                        subpixelPosition: position,
                        scale: scale
                    )
                )
                let canvas = Canvas(scale: scale)
                let origin = try #require(
                    bitmap.metrics.originPixel(forGlyphAt: point, scale: scale)
                )
                #expect(
                    canvas.copying(bitmap, to: origin)
                        == canvas.drawing(glyph, font: font, at: point),
                    "glyph \(glyph) of \(CTFontCopyPostScriptName(font)) at \(CTFontGetSize(font)) points, origin \(pixel) in pixels"
                )
            }
        }
    }
}

@Test(
    "Each glyph that Core Text shapes for the text-correctness corpus matches drawing it in place",
    arguments: [CGFloat(2), CGFloat(3)]
)
func shapedCorpusGlyphsMatchDrawingInPlace(scale: CGFloat) throws {
    let canvas = Canvas(scale: scale, points: 128)
    let left = 30 * scale
    let baseline = 64 * scale
    var compared = Set<String>()
    for (name, text) in try LayoutSamples.corpus() {
        let attributes = [kCTFontAttributeName: UIFont.systemFont(ofSize: 17)] as CFDictionary
        let string = try #require(CFAttributedStringCreate(nil, text as CFString, attributes))
        let line = CTLineCreateWithAttributedString(string)
        let runs = try #require(CTLineGetGlyphRuns(line) as? [CTRun])
        #expect(!runs.isEmpty, "\(name) sample")
        for run in runs {
            let runAttributes = CTRunGetAttributes(run) as NSDictionary
            let fontValue = try #require(runAttributes[kCTFontAttributeName])
            let font = fontValue as! CTFont
            let count = CTRunGetGlyphCount(run)
            var runGlyphs = [CGGlyph](repeating: 0, count: count)
            var positions = [CGPoint](repeating: .zero, count: count)
            CTRunGetGlyphs(run, CFRange(location: 0, length: count), &runGlyphs)
            CTRunGetPositions(run, CFRange(location: 0, length: count), &positions)
            let numberOfPositions = GlyphRasterizer.numberOfSubpixelPositions(
                for: font,
                scale: scale
            )
            for (glyph, position) in zip(runGlyphs, positions) {
                let x = position.x * scale
                let pixel = CGPoint(
                    x: left + x - x.rounded(.down),
                    y: baseline - position.y * scale
                )
                let isColor = GlyphRasterizer.isColorGlyph(glyph, in: font)
                let subpixelPosition =
                    isColor
                    ? 0
                    : GlyphRasterizer.subpixelPosition(
                        forOriginAt: pixel.x,
                        numberOfPositions: numberOfPositions
                    )
                let fontName = CTFontCopyPostScriptName(font) as String
                guard
                    compared.insert("\(fontName) \(glyph) \(subpixelPosition) \(pixel.y)").inserted
                else {
                    continue
                }
                let bitmap = try #require(
                    GlyphRasterizer.bitmap(
                        of: glyph,
                        in: font,
                        subpixelPosition: subpixelPosition,
                        scale: scale
                    )
                )
                let point = CGPoint(x: pixel.x / scale, y: pixel.y / scale)
                let origin = try #require(
                    bitmap.metrics.originPixel(forGlyphAt: point, scale: scale)
                )
                let reference = canvas.drawing(glyph, font: font, at: point)
                let description =
                    "glyph \(glyph) of \(fontName) in the \(name) sample, origin \(pixel) in pixels"
                let inside = CGRect(x: 0, y: 0, width: canvas.side, height: canvas.side)
                    .insetBy(dx: 1, dy: 1)
                let metrics = bitmap.metrics
                let bitmapRect = CGRect(
                    x: origin.x + metrics.left,
                    y: origin.y - metrics.top,
                    width: metrics.width,
                    height: metrics.height
                )
                #expect(
                    bitmapRect.isEmpty || inside.contains(bitmapRect),
                    "\(description) has its bitmap past the edge of the canvas"
                )
                if let ink = canvas.inkBounds(of: reference) {
                    #expect(
                        inside.contains(ink),
                        "\(description) has Core Text's ink at the edge of the canvas"
                    )
                }
                #expect(canvas.copying(bitmap, to: origin) == reference, "\(description)")
            }
        }
    }
}

@Test(
    "A color glyph's image that lies halfway between two pixels, or within a hair of it, lands where Core Text puts it",
    arguments: [CGFloat(2), CGFloat(3)]
)
func colorImagesRoundLikeCoreText(scale: CGFloat) throws {
    let fractions = [0, 0.25, 0.4985, 0.499, 0.4995, 0.5, 0.5005, 0.501, 0.5015]
    for size in [CGFloat(10), 17, 25, 33] {
        let font = CTFontCreateWithName("AppleColorEmoji" as CFString, size, nil)
        let glyph = try #require(glyphs(of: "😀", in: font).first)
        var bounds = CGRect.zero
        var glyphs = [glyph]
        CTFontGetBoundingRectsForGlyphs(font, .horizontal, &glyphs, &bounds, 1)
        let bitmap = try #require(
            GlyphRasterizer.bitmap(of: glyph, in: font, subpixelPosition: 0, scale: scale)
        )
        for fractionX in fractions {
            for fractionY in fractions {
                let corner = CGPoint(
                    x: 10 + fractionX,
                    y: CGFloat(Canvas(scale: scale).side) - 10 + fractionY
                )
                let pixel = CGPoint(
                    x: corner.x - bounds.minX * scale,
                    y: corner.y + bounds.minY * scale
                )
                let point = CGPoint(x: pixel.x / scale, y: pixel.y / scale)
                let canvas = Canvas(scale: scale)
                let origin = try #require(
                    bitmap.metrics.originPixel(
                        forGlyphAt: point,
                        lineOrigin: canvas.origin,
                        scale: scale
                    )
                )
                #expect(
                    canvas.copying(bitmap, to: origin)
                        == canvas.drawing(glyph, font: font, at: point),
                    "\(size) points, image corner at \(corner) in pixels"
                )
            }
        }
    }
}

@Test(
    "A color glyph's image that lies halfway between two pixels from its line's origin moves away from that origin",
    arguments: [false, true]
)
func colorImagesRoundAwayFromTheLineOrigin(isFlipped: Bool) throws {
    let scale = CGFloat(3)
    let font = CTFontCreateWithName("AppleColorEmoji" as CFString, 30, nil)
    let glyph = try #require(glyphs(of: "😀", in: font).first)
    var bounds = CGRect.zero
    var glyphs = [glyph]
    CTFontGetBoundingRectsForGlyphs(font, .horizontal, &glyphs, &bounds, 1)
    try #require(bounds.minX * scale == 1.5 && bounds.minY * scale == -13.5)
    let canvas = Canvas(scale: scale, points: 120)
    let lineOrigin = CGPoint(x: 50, y: 50)
    let bitmap = try #require(
        GlyphRasterizer.bitmap(
            of: glyph,
            in: font,
            subpixelPosition: 0,
            imageSubpixelPosition: GlyphRasterizer.imageSubpixelPosition(
                forLineAt: lineOrigin,
                scale: scale
            ),
            scale: scale
        )
    )
    for offset in [(20, 0), (-20, 0), (20, -10), (20, 10)] {
        let point = CGPoint(
            x: lineOrigin.x + CGFloat(offset.0),
            y: lineOrigin.y + CGFloat(offset.1)
        )
        let origin = try #require(
            bitmap.metrics.originPixel(forGlyphAt: point, lineOrigin: lineOrigin, scale: scale)
        )
        let drawn = canvas.drawing(
            glyph,
            font: font,
            at: point,
            fromLineAt: lineOrigin,
            isFlipped: isFlipped
        )
        #expect(canvas.copying(bitmap, to: origin) == drawn, "glyph at \(offset) from the line")
    }
}

@Test(
    "A color glyph's image that lies halfway between two pixels from a line's origin off the pixel grid moves away from that origin",
    arguments: [false, true]
)
func colorImagesRoundFromALineOriginOffTheGrid(isFlipped: Bool) throws {
    let scale = CGFloat(3)
    let font = CTFontCreateWithName("AppleColorEmoji" as CFString, 30, nil)
    let glyph = try #require(glyphs(of: "😀", in: font).first)
    let lineOrigin = CGPoint(x: 5.4, y: 50)
    let point = CGPoint(x: 27.4, y: 50)
    try #require(point.x * scale - lineOrigin.x * scale < (point.x - lineOrigin.x) * scale)
    let bitmap = try #require(
        GlyphRasterizer.bitmap(
            of: glyph,
            in: font,
            subpixelPosition: 0,
            imageSubpixelPosition: GlyphRasterizer.imageSubpixelPosition(
                forLineAt: lineOrigin,
                scale: scale
            ),
            scale: scale
        )
    )
    let origin = try #require(
        bitmap.metrics.originPixel(forGlyphAt: point, lineOrigin: lineOrigin, scale: scale)
    )
    let canvas = Canvas(scale: scale, points: 120)
    #expect(
        canvas.copying(bitmap, to: origin)
            == canvas.drawing(
                glyph,
                font: font,
                at: point,
                fromLineAt: lineOrigin,
                isFlipped: isFlipped
            )
    )
}

@Test(
    "The bitmap of an outline in a color font covers all the ink that Core Text paints for it",
    arguments: [CGFloat(2), CGFloat(3)]
)
func colorFontOutlinesKeepTheirInk(scale: CGFloat) throws {
    var enlarged = CGAffineTransform(scaleX: 8, y: 8)
    let system = UIFont.systemFont(ofSize: 17) as CTFont
    let bases = [system, CTFontCreateCopyWithAttributes(system, 17, &enlarged, nil)]
    for base in bases {
        let font = CTFontCreateForString(
            base,
            "*\u{FE0F}" as CFString,
            CFRange(location: 0, length: 2)
        )
        try expectInkKept(of: "*#1", in: font, scale: scale)
    }
}

@Test("A large outline in a color font keeps its ink when its margin or bounds would not fit")
func largeColorFontOutlinesKeepTheirInk() throws {
    let cases: [(size: CGFloat, baseline: CGFloat, points: CGFloat)] = [
        (200, 250, 300), (360, 400, 500), (400, 440, 560),
    ]
    for (size, baseline, points) in cases {
        let font = CTFontCreateForString(
            UIFont.systemFont(ofSize: size) as CTFont,
            "🇦" as CFString,
            CFRange(location: 0, length: 2)
        )
        try expectInkKept(of: "🇦", in: font, scale: 3, baseline: baseline, points: points)
    }
}

private func expectInkKept(
    of text: String,
    in font: CTFont,
    scale: CGFloat,
    baseline: CGFloat = 150,
    points: CGFloat = 200
) throws {
    let count = GlyphRasterizer.numberOfSubpixelPositions(for: font, scale: scale)
    for glyph in glyphs(of: text, in: font) {
        #expect(!GlyphRasterizer.isColorGlyph(glyph, in: font))
        for fraction in [CGFloat(0), 0.25, 0.5, 0.75] {
            let pixel = CGPoint(x: 30 * scale + fraction, y: baseline * scale + fraction)
            let point = CGPoint(x: pixel.x / scale, y: pixel.y / scale)
            let position = GlyphRasterizer.subpixelPosition(
                forOriginAt: pixel.x,
                numberOfPositions: count
            )
            let bitmap = try #require(
                GlyphRasterizer.bitmap(
                    of: glyph,
                    in: font,
                    subpixelPosition: position,
                    scale: scale
                )
            )
            let origin = try #require(
                bitmap.metrics.originPixel(forGlyphAt: point, scale: scale)
            )
            let canvas = Canvas(scale: scale, points: points)
            let drawn = try #require(
                canvas.inkBounds(of: canvas.drawing(glyph, font: font, at: point))
            )
            let copied = try #require(canvas.inkBounds(of: canvas.copying(bitmap, to: origin)))
            #expect(
                copied.insetBy(dx: -1, dy: -1).contains(drawn),
                "glyph \(glyph) at \(pixel) in pixels, Core Text ink \(drawn), bitmap ink \(copied)"
            )
        }
    }
}

@Test(
    "A glyph that draws outside every bounds its font reports keeps all its ink",
    arguments: [CGFloat(2), CGFloat(3)]
)
func inkOutsideTheBoundsIsKept(scale: CGFloat) throws {
    for size in [CGFloat(17), 120] {
        let font = CTFontCreateWithName("PingFangSC-Regular" as CFString, size, nil)
        for glyph in glyphs(of: "文字", in: font) {
            let point = CGPoint(x: 30, y: 150)
            let canvas = Canvas(scale: scale, points: 200)
            let drawn = try #require(
                canvas.inkBounds(of: canvas.drawing(glyph, font: font, at: point))
            )
            let bitmap = try #require(
                GlyphRasterizer.bitmap(of: glyph, in: font, subpixelPosition: 0, scale: scale)
            )
            let origin = try #require(bitmap.metrics.originPixel(forGlyphAt: point, scale: scale))
            let copied = try #require(canvas.inkBounds(of: canvas.copying(bitmap, to: origin)))
            #expect(
                copied.insetBy(dx: -1, dy: -1).contains(drawn),
                "glyph \(glyph) at \(size) points, Core Text ink \(drawn), bitmap ink \(copied)"
            )
        }
    }
}

@Test("A glyph in a font stretched along one axis keeps its ink when the bitmap has room for it")
func stretchedGlyphsKeepTheirInk() throws {
    for (x, y) in [(CGFloat(1), CGFloat(1.5)), (1.5, 1)] {
        var matrix = CGAffineTransform(scaleX: x, y: y)
        let font = CTFontCreateWithName("PingFangSC-Regular" as CFString, 120, &matrix)
        try expectInkKept(of: "文字", in: font, scale: 3, baseline: 250, points: 300)
    }
}

@Test("An outline that Core Graphics draws at its exact origin lands within half a pixel of it")
func exactOriginOutlinesLandWithinHalfAPixel() throws {
    var slanted = CGAffineTransform(a: 1, b: 0, c: 0.25, d: 1, tx: 0, ty: 0)
    var tall = CGAffineTransform(scaleX: 1, y: 36)
    let fonts = [
        CTFontCreateWithName("Helvetica" as CFString, 342, nil),
        CTFontCreateWithName("Helvetica" as CFString, 300, &slanted),
        CTFontCreateWithName("Helvetica" as CFString, 10, &tall),
    ]
    let scale = CGFloat(3)
    let canvas = Canvas(scale: scale, points: 700 / scale)
    for font in fonts {
        let count = GlyphRasterizer.numberOfSubpixelPositions(for: font, scale: scale)
        for glyph in glyphs(of: ".", in: font) {
            for fraction in [CGFloat(0), 0.25, 0.5, 0.75] {
                let pixel = CGPoint(x: 60 + fraction, y: 500 + fraction)
                let point = CGPoint(x: pixel.x / scale, y: pixel.y / scale)
                let position = GlyphRasterizer.subpixelPosition(
                    forOriginAt: pixel.x,
                    numberOfPositions: count
                )
                let bitmap = try #require(
                    GlyphRasterizer.bitmap(
                        of: glyph,
                        in: font,
                        subpixelPosition: position,
                        scale: scale
                    )
                )
                let origin = try #require(
                    bitmap.metrics.originPixel(forGlyphAt: point, scale: scale)
                )
                let middle = CGPoint(x: CGFloat(origin.x) + 0.5, y: CGFloat(origin.y) - 0.5)
                #expect(abs(middle.x - pixel.x) <= 0.5 && abs(middle.y - pixel.y) <= 0.5)
                let placed = CGPoint(x: middle.x / scale, y: middle.y / scale)
                #expect(
                    canvas.copying(bitmap, to: origin)
                        == canvas.drawing(glyph, font: font, at: placed),
                    "glyph \(glyph) at \(CTFontGetSize(font)) points, origin \(pixel) in pixels"
                )
            }
        }
    }
}

@Test("A color glyph gets a bitmap when its image fits the maximum side once it rounds to pixels")
func colorGlyphsFitOnceRounded() throws {
    let scale = CGFloat(3)
    let canvas = Canvas(scale: scale, points: 400)
    for size in [CGFloat(339.9), 340] {
        let font = CTFontCreateWithName("AppleColorEmoji" as CFString, size, nil)
        for glyph in glyphs(of: "😀", in: font) {
            let bitmap = try #require(
                GlyphRasterizer.bitmap(of: glyph, in: font, subpixelPosition: 0, scale: scale),
                "😀 at \(size) points"
            )
            let point = CGPoint(x: 20, y: 300)
            let origin = try #require(
                bitmap.metrics.originPixel(
                    forGlyphAt: point,
                    lineOrigin: canvas.origin,
                    scale: scale
                )
            )
            #expect(
                canvas.copying(bitmap, to: origin) == canvas.drawing(glyph, font: font, at: point),
                "😀 at \(size) points"
            )
        }
    }
}

@Test("A regional indicator without its pair is an outline in the text color, not a color image")
func loneRegionalIndicatorsAreOutlines() throws {
    let font = CTFontCreateWithName("AppleColorEmoji" as CFString, 17, nil)
    let indicator = try #require(glyphs(of: "🇦", in: font).first)
    let face = try #require(glyphs(of: "😀", in: font).first)
    #expect(!GlyphRasterizer.isColorGlyph(indicator, in: font))
    #expect(GlyphRasterizer.isColorGlyph(face, in: font))
    let bitmap = try #require(
        GlyphRasterizer.bitmap(of: indicator, in: font, subpixelPosition: 0, scale: 2)
    )
    #expect(!bitmap.metrics.isColor && bitmap.bytesPerRow == bitmap.metrics.width)
}

@Test("The tag characters of a flag that is still streaming in are not color images")
func incompleteFlagTagsAreNotColorImages() throws {
    let font = CTFontCreateWithName("AppleColorEmoji" as CFString, 17, nil)
    let tags = glyphs(of: "\u{E0067}\u{E0062}", in: font)
    try #require(tags.count == 2)
    for tag in tags {
        #expect(!GlyphRasterizer.isColorGlyph(tag, in: font))
    }
    let flag = try #require(glyphs(of: "\u{1F3F4}", in: font).first)
    #expect(GlyphRasterizer.isColorGlyph(flag, in: font))
}

@Test("A glyph that paints no pixel has an empty bitmap even when its font reports bounds")
func inklessGlyphsHaveEmptyBitmaps() throws {
    let font = CTFontCreateWithName("HoeflerText-Regular" as CFString, 17, nil)
    var glyph = try #require(glyphs(of: "\u{0338}", in: font).first)
    var bounds = CGRect.zero
    CTFontGetBoundingRectsForGlyphs(font, .horizontal, &glyph, &bounds, 1)
    #expect(!bounds.isEmpty)
    let bitmap = try #require(
        GlyphRasterizer.bitmap(of: glyph, in: font, subpixelPosition: 0, scale: 2)
    )
    #expect(bitmap.metrics.width == 0 && bitmap.pixels.isEmpty)
}

@Test(
    "A bitmap stays within the maximum byte count with its padding and holds any ink that fits it",
    arguments: [("Georgia-Italic", "M", CGFloat(811)), ("AppleColorEmoji", "\u{1F600}", 340)]
)
func bitmapsStayWithinTheMaximumByteCount(name: String, text: String, fittingSize: CGFloat) throws {
    let fitting = CTFontCreateWithName(name as CFString, fittingSize, nil)
    let larger = CTFontCreateWithName(name as CFString, fittingSize + 1, nil)
    for (glyph, largerGlyph) in zip(glyphs(of: text, in: fitting), glyphs(of: text, in: larger)) {
        let bitmap = try #require(
            GlyphRasterizer.bitmap(of: glyph, in: fitting, subpixelPosition: 0, scale: 3)
        )
        #expect(bitmap.metrics.width <= GlyphRasterizer.maximumSide)
        #expect(bitmap.metrics.height <= GlyphRasterizer.maximumSide)
        #expect(bitmap.pixels.count <= GlyphRasterizer.maximumByteCount)
        #expect(bitmap.pixels.count > GlyphRasterizer.maximumByteCount * 99 / 100)
        #expect(
            GlyphRasterizer.bitmap(of: largerGlyph, in: larger, subpixelPosition: 0, scale: 3)
                == nil
        )
    }
}

@Test("A bitmap wider and taller than 1,024 pixels holds all of its glyph's ink")
func bitmapsLargerThan1024PixelsHoldAllInk() throws {
    let font = CTFontCreateWithName("Georgia-Italic" as CFString, 520, nil)
    for glyph in glyphs(of: "M", in: font) {
        let bitmap = try #require(
            GlyphRasterizer.bitmap(of: glyph, in: font, subpixelPosition: 0, scale: 3)
        )
        #expect(bitmap.metrics.width > 1_024)
        #expect(bitmap.metrics.height > 1_024)
    }
    try expectInkKept(of: "M", in: font, scale: 3, baseline: 420, points: 600)
}

@Test("A glyph too large for any bitmap returns nil instead of trapping")
func hugeGlyphsReturnNil() {
    for (name, size) in [("Helvetica", CGFloat(1e20)), ("Zapfino", .greatestFiniteMagnitude)] {
        let font = CTFontCreateWithName(name as CFString, size, nil)
        for glyph in glyphs(of: "AM", in: font) {
            let bitmap = GlyphRasterizer.bitmap(of: glyph, in: font, subpixelPosition: 0, scale: 2)
            #expect(bitmap == nil, "glyph \(glyph) of \(name) at \(size) points")
            let merges = GlyphRasterizer.mergesOverlappingGlyphs(in: font, drawing: glyph, scale: 2)
            #expect(merges == nil, "glyph \(glyph) of \(name) at \(size) points")
        }
    }
}

@Test("Glyphs with faint edges tell that a font blends them, as its other glyphs do")
func faintGlyphsTellThatAFontBlends() throws {
    let font = CTFontCreateWithName("Futura-CondensedExtraBold" as CFString, 7, nil)
    for glyph in glyphs(of: "AI", in: font) {
        #expect(
            GlyphRasterizer.mergesOverlappingGlyphs(in: font, drawing: glyph, scale: 2) == false
        )
    }
}

@Test("Far and nonfinite origins get no pixel and never trap")
func farOriginsHaveNoPixel() throws {
    let font = CTFontCreateWithName("Helvetica" as CFString, 17, nil)
    let glyph = try #require(glyphs(of: "a", in: font).first)
    let bitmap = try #require(
        GlyphRasterizer.bitmap(of: glyph, in: font, subpixelPosition: 0, scale: 2)
    )
    let metrics = bitmap.metrics
    #expect(metrics.originPixel(forGlyphAt: CGPoint(x: 6.67e19, y: 10), scale: 2) == nil)
    #expect(metrics.originPixel(forGlyphAt: CGPoint(x: 10, y: -.infinity), scale: 2) == nil)
    for x in [CGFloat.infinity, -.infinity, .nan] {
        #expect(GlyphRasterizer.subpixelPosition(forOriginAt: x, numberOfPositions: 3) == 0)
        #expect(metrics.originPixel(forGlyphAt: CGPoint(x: x, y: 10), scale: 2) == nil)
    }
    #expect(metrics.originPixel(forGlyphAt: CGPoint(x: 10, y: 10), scale: 2) != nil)
}

@Test("Glyphs that workers prefetch reach the main thread without being rasterized there")
func prefetchedGlyphsSkipTheMainThread() async throws {
    let fontInstances = FontInstances()
    let font = UIFont.systemFont(ofSize: 17)
    let identifier = fontInstances.identifier(for: font)
    let keys = glyphs(of: "The quick brown fox jumps over the lazy dog", in: font as CTFont).map {
        GlyphKey(fontInstance: identifier, glyph: $0, scale: 3)
    }
    let cache = GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: 1 << 20)
    await withTaskGroup(of: Void.self) { group in
        for worker in 0..<4 {
            group.addTask {
                cache.prefetch(worker.isMultiple(of: 2) ? keys : keys.reversed())
            }
        }
    }
    for key in Set(keys) {
        let taken = try #require(cache.take(key))
        let rasterized = try #require(
            GlyphRasterizer.bitmap(
                of: key.glyph,
                in: font as CTFont,
                subpixelPosition: 0,
                scale: 3
            )
        )
        #expect(taken.pixels == rasterized.pixels && taken.metrics == rasterized.metrics)
    }
    #expect(cache.rasterizedOnMainThreadCount == 0)
    #expect(cache.prefetchedCount == 0)
}

@Test("Prefetched bitmaps over the cost limit are discarded oldest first")
func oldestBitmapsAreDiscardedFirst() throws {
    let fontInstances = FontInstances()
    let font = UIFont.systemFont(ofSize: 40)
    let identifier = fontInstances.identifier(for: font)
    let keys = glyphs(of: "MWQ", in: font as CTFont).map {
        GlyphKey(fontInstance: identifier, glyph: $0, scale: 3)
    }
    let costs = try keys.map {
        try #require(
            GlyphRasterizer.bitmap(
                of: $0.glyph,
                in: font as CTFont,
                subpixelPosition: 0,
                scale: 3
            )
        ).pixels.count
    }
    let cache = GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: costs[1] + costs[2])
    for key in keys {
        cache.prefetch([key])
    }
    #expect(cache.prefetchedCount == 2)
    _ = cache.take(keys[1])
    _ = cache.take(keys[2])
    #expect(cache.rasterizedOnMainThreadCount == 0)
    _ = cache.take(keys[0])
    #expect(cache.rasterizedOnMainThreadCount == 1)
}

@Test("A bitmap larger than the whole cost limit leaves the prefetched bitmaps in place")
func oversizedBitmapsAreNotKept() throws {
    let fontInstances = FontInstances()
    let font = UIFont.systemFont(ofSize: 17)
    let emoji = CTFontCreateWithName("AppleColorEmoji" as CFString, 17, nil)
    let identifier = fontInstances.identifier(for: font)
    let letters = glyphs(of: "abc", in: font as CTFont).map {
        GlyphKey(fontInstance: identifier, glyph: $0, scale: 2)
    }
    let face = try #require(glyphs(of: "😀", in: emoji).first)
    let large = GlyphKey(
        fontInstance: fontInstances.identifier(for: emoji as UIFont),
        glyph: face,
        scale: 2
    )
    let cache = GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: 4096)
    cache.prefetch(letters)
    #expect(cache.prefetchedCount == 3)
    cache.prefetch([large])
    #expect(cache.prefetchedCount == 3)
}

@Test("A bitmap that fills the whole cost limit displaces more than 64 older bitmaps")
func fullSizeBitmapsDisplaceManyOlderOnes() throws {
    let fontInstances = FontInstances()
    let font = UIFont.systemFont(ofSize: 17)
    let emoji = CTFontCreateWithName("AppleColorEmoji" as CFString, 80, nil)
    let identifier = fontInstances.identifier(for: font)
    let text = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
    let letters = glyphs(of: text, in: font as CTFont)
    let small = letters.flatMap { glyph in
        [UInt8(2), 3].map { GlyphKey(fontInstance: identifier, glyph: glyph, scale: $0) }
    }
    let face = try #require(glyphs(of: "😀", in: emoji).first)
    let cost = try #require(
        GlyphRasterizer.bitmap(of: face, in: emoji, subpixelPosition: 0, scale: 3)
    ).pixels.count
    let large = GlyphKey(
        fontInstance: fontInstances.identifier(for: emoji as UIFont),
        glyph: face,
        scale: 3
    )
    let cache = GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: cost)
    cache.prefetch(small)
    try #require(small.count > 64 && cache.prefetchedCount == small.count)
    cache.prefetch([large])
    #expect(cache.prefetchedCount == 1)
    _ = cache.take(large)
    #expect(cache.rasterizedOnMainThreadCount == 0)
}

@Test("Workers prefetch a glyph again only after the atlas evicts it")
func evictedGlyphsArePrefetchedAgain() throws {
    let fontInstances = FontInstances()
    let font = UIFont.systemFont(ofSize: 17)
    let glyph = try #require(glyphs(of: "a", in: font as CTFont).first)
    let key = GlyphKey(fontInstance: fontInstances.identifier(for: font), glyph: glyph, scale: 2)
    let cache = GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: 1 << 20)
    _ = cache.take(key)
    cache.prefetch([key])
    #expect(cache.prefetchedCount == 0)
    cache.noteEvicted([key])
    cache.prefetch([key])
    #expect(cache.prefetchedCount == 1)
}

@Test("A glyph that the main thread fails to rasterize is not treated as in the atlas")
func failedTakesLeaveTheAtlas() throws {
    let fontInstances = FontInstances()
    let font = UIFont.systemFont(ofSize: 17)
    let glyph = try #require(glyphs(of: "a", in: font as CTFont).first)
    let key = GlyphKey(fontInstance: 0, glyph: glyph, scale: 2)
    let cache = GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: 1 << 20)
    #expect(cache.take(key) == nil)
    #expect(cache.rasterizedOnMainThreadCount == 0)
    #expect(fontInstances.identifier(for: font) == key.fontInstance)
    cache.prefetch([key])
    #expect(cache.prefetchedCount == 1)
}

private func glyphs(of text: String, in font: CTFont) -> [CGGlyph] {
    let characters = Array(text.utf16)
    var glyphs = [CGGlyph](repeating: 0, count: characters.count)
    CTFontGetGlyphsForCharacters(font, characters, &glyphs, characters.count)
    return glyphs.filter { $0 != 0 }
}

/// A square of premultiplied BGRA pixels in sRGB, laid out like the bitmap of a color glyph, 80
/// points on a side by default.
///
/// It holds every sample glyph whole, so a comparison sees all of the glyph's ink.
private struct Canvas {
    let side: Int
    let scale: CGFloat

    init(scale: CGFloat, points: CGFloat = 80) {
        side = Int(points * scale)
        self.scale = scale
    }

    /// The point that ``drawing(_:font:at:)`` draws from, the canvas's bottom left corner, in
    /// points from the top left.
    var origin: CGPoint {
        CGPoint(x: 0, y: CGFloat(side) / scale)
    }

    /// Draws a glyph with Core Text at a point measured from the top left, in points.
    func drawing(_ glyph: CGGlyph, font: CTFont, at point: CGPoint) -> [UInt8] {
        drawing { context in
            context.scaleBy(x: scale, y: scale)
            var glyph = glyph
            var position = CGPoint(x: point.x, y: CGFloat(side) / scale - point.y)
            CTFontDrawGlyphs(font, &glyph, &position, 1, context)
        }
    }

    /// Draws a glyph with Core Text from the origin of its line, as TextKit draws a line, in a
    /// context that is flipped as UIKit's contexts are or one that is not.
    ///
    /// - Parameters:
    ///   - glyph: The glyph.
    ///   - font: The font.
    ///   - point: The glyph's origin in points from the top left.
    ///   - lineOrigin: The line's origin in points from the top left.
    ///   - isFlipped: Whether y grows downward in the context.
    /// - Returns: The canvas's pixels.
    func drawing(
        _ glyph: CGGlyph,
        font: CTFont,
        at point: CGPoint,
        fromLineAt lineOrigin: CGPoint,
        isFlipped: Bool
    ) -> [UInt8] {
        drawing { context in
            var glyph = glyph
            var position = CGPoint(x: point.x - lineOrigin.x, y: lineOrigin.y - point.y)
            if isFlipped {
                context.translateBy(x: 0, y: CGFloat(side))
                context.scaleBy(x: scale, y: -scale)
                context.translateBy(x: lineOrigin.x, y: lineOrigin.y)
                context.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
            } else {
                context.scaleBy(x: scale, y: scale)
                context.translateBy(x: lineOrigin.x, y: CGFloat(side) / scale - lineOrigin.y)
            }
            CTFontDrawGlyphs(font, &glyph, &position, 1, context)
        }
    }

    private func drawing(_ draw: (CGContext) -> Void) -> [UInt8] {
        var pixels = [UInt8](repeating: 0, count: side * side * 4)
        pixels.withUnsafeMutableBytes { buffer in
            guard
                let space = CGColorSpace(name: CGColorSpace.sRGB),
                let context = CGContext(
                    data: buffer.baseAddress,
                    width: side,
                    height: side,
                    bitsPerComponent: 8,
                    bytesPerRow: side * 4,
                    space: space,
                    bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue
                        | CGBitmapInfo.byteOrder32Little.rawValue
                )
            else {
                return
            }
            draw(context)
        }
        return pixels
    }

    /// Returns the smallest rectangle of whole pixels that holds every pixel with any alpha, or
    /// `nil` if no pixel has any.
    func inkBounds(of pixels: [UInt8]) -> CGRect? {
        var ink = CGRect.null
        for y in 0..<side {
            for x in 0..<side where pixels[(y * side + x) * 4 + 3] != 0 {
                ink = ink.union(CGRect(x: x, y: y, width: 1, height: 1))
            }
        }
        return ink.isNull ? nil : ink
    }

    /// Copies a glyph's bitmap onto an empty canvas, with the glyph's origin at a pixel.
    func copying(_ bitmap: GlyphBitmap, to origin: (x: Int, y: Int)) -> [UInt8] {
        var pixels = [UInt8](repeating: 0, count: side * side * 4)
        let metrics = bitmap.metrics
        for row in 0..<metrics.height {
            for column in 0..<metrics.width {
                let x = origin.x + metrics.left + column
                let y = origin.y - metrics.top + row
                guard (0..<side).contains(x), (0..<side).contains(y) else {
                    continue
                }
                let target = (y * side + x) * 4
                if metrics.isColor {
                    let source = row * bitmap.bytesPerRow + column * 4
                    pixels[target..<target + 4] = bitmap.pixels[source..<source + 4]
                } else {
                    pixels[target + 3] = bitmap.pixels[row * bitmap.bytesPerRow + column]
                }
            }
        }
        return pixels
    }
}
