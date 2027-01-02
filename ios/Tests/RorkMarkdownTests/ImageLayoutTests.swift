@testable import RorkMarkdown
import SwiftUI
import Testing
import UIKit

/// Gives each image a box of a fixed size, and no box to an image whose address is `none`.
struct BoxRenderer: MarkdownImageRenderer {
    var size = CGSize(width: 40, height: 60)

    nonisolated func size(
        of image: MarkdownImage,
        in context: MarkdownImageContext
    ) -> MarkdownImageSize {
        image.source == "none" ? .alternativeText : .fixed(size)
    }

    func makeBody(image: MarkdownImage) -> some View {
        Button(image.alternativeText) {}
    }
}

/// Lays out the first element of a document with the core.
private func layoutFirstElement(
    of source: String,
    with renderer: some MarkdownImageRenderer,
    style: LayoutStyle = TextSize.standard.style,
    isComplete: Bool = true
) throws -> CoreBlockLayout {
    try CoreBlockLayout.layout(
        of: TestDocument(markdown: source, isComplete: isComplete),
        style: style,
        width: LayoutSample.width,
        fonts: CoreFontState(),
        imageRenderer: ImageRenderer(renderer)
    )
}

@MainActor
@Test(
    "The box of an image takes the image's place in the text",
    arguments: [
        ("Öffne ![Symbol](a.png) jetzt.", false, nil),
        ("- Öffne ~~[![Symbol](a.png)](https://example.com)~~ jetzt.", false, "Symbol"),
        ("> افتح ![رمز](a.png) الآن.", true, nil),
    ] as [(String, Bool, String?)]
)
func imageBoxTakesThePlaceOfTheImage(
    source: String,
    isRightToLeft: Bool,
    linkText: String?
) throws {
    let renderer = BoxRenderer()
    let text = try TestDocument(markdown: source).texts(
        fonts: CoreFontState(),
        imageRenderer: ImageRenderer(renderer)
    )[0]
    let layout = text.layout
    let image = try #require(layout.images.first)
    #expect(layout.images.count == 1)
    #expect(Int(image.identity) == Array(source.utf16).firstIndex(of: 0x21))
    let box = image.frame
    #expect(box.size == renderer.size)

    let line = try #require(layout.lines.first)
    #expect(layout.lines.count == 1)
    #expect(box.maxY > line.baseline && box.maxY <= line.bounds.maxY)
    #expect(line.bounds.minY <= box.minY)

    let offset = image.offset
    #expect((layout.text as NSString).character(at: offset) == 0xFFFC)
    #expect(text.characterRange(at: CGPoint(x: box.midX, y: box.midY)) == offset..<(offset + 1))
    let before = text.offset(closestTo: CGPoint(x: box.minX + 1, y: box.midY))
    #expect(before == (isRightToLeft ? offset + 1 : offset))
    #expect(
        layout.rectangles(lines: 0..<1, scale: 3).allSatisfy { !$0.frame.intersects(box) },
        "A strikethrough or an underline crosses the box."
    )
    #expect(layout.links.map(\.text) == [linkText].compactMap(\.self))
    for link in layout.links {
        #expect(link.frames.contains { $0.minX <= box.minX && $0.maxX >= box.maxX })
    }
}

@Test("Boxes wrap like words, and an image without a size shows its alternative text")
func imageBoxesWrap() throws {
    let size = CGSize(width: 200, height: 100)
    let layout = try layoutFirstElement(
        of: "> é ![a](a.png) ![b](b.png) ![shown](none)\n>\n> ü ![d](d.png)",
        with: BoxRenderer(size: size)
    )
    #expect(layout.text == "é \u{FFFC} \u{FFFC} shown\nü \u{FFFC}")
    #expect(layout.images.map(\.image.source) == ["a.png", "b.png", "d.png"])
    #expect(layout.lines.count == 3)
    for (line, image) in zip(layout.lines, layout.images) {
        #expect(image.frame.size == size)
        #expect(line.bounds.minY <= image.frame.minY)
        #expect(image.frame.maxY <= line.bounds.maxY)
    }
}

@MainActor
@Test(
    "An image whose address has not ended shows its alternative text only without a renderer",
    arguments: [false, true]
)
func openImageShowsItsAlternativeText(drawsImages: Bool) async throws {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style
    )
    document.layout.setImageRenderer(drawsImages ? ImageRenderer(BoxRenderer()) : nil)
    document.update(text: "See ![cat](https://example.com/", isComplete: false)
    await document.layout.waitForLayout()
    let layout = try #require(document.layout.allFragments().first).layout
    #expect(layout.text == (drawsImages ? "See " : "See cat"))

    let start = try #require(document.layout.textStart)
    let end = try #require(document.layout.textEnd)
    #expect(document.layout.copy(from: start, to: end).plainText == layout.text)
}

@MainActor
@Test(
    "A formula beside an image and an HTML tag is typeset, with a renderer for images and without",
    arguments: [false, true]
)
func formulaBesideAnImageIsTypeset(drawsImages: Bool) async throws {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style
    )
    document.layout.setImageRenderer(drawsImages ? ImageRenderer(BoxRenderer()) : nil)
    document.update(text: "An <b>area</b> ![chart](a.png) of $x^2$", isComplete: true)
    await document.layout.waitForLayout()
    let layout = try #require(document.layout.allFragments().first).layout
    #expect(layout.text.contains("chart") != drawsImages)
    #expect(layout.formulas.map(\.showsSource) == [false])
}

@Test("A box wider than its line shrinks to the line, and a size that is not positive gives no box")
func imageBoxesFitTheirLines() throws {
    let source = "- ![a](a.png)"
    let wide = try layoutFirstElement(
        of: source,
        with: BoxRenderer(size: CGSize(width: 3_000, height: 1_500))
    )
    let box = try #require(wide.images.first).frame
    let indent = box.minX
    #expect(indent > 0)
    #expect(abs(box.maxX - LayoutSample.width) < 0.01)
    #expect(abs(box.height * 2 - box.width) < 0.01)
    for size in [CGSize(width: 0, height: 10), CGSize(width: CGFloat.nan, height: 10)] {
        let layout = try layoutFirstElement(of: source, with: BoxRenderer(size: size))
        #expect(layout.images.isEmpty)
        #expect(layout.text.hasSuffix("a"))
    }
}

@Test("A paragraph of only an image keeps no space for letters above or below the image")
func imageAloneHasNoSpaceForLetters() throws {
    var style = TextSize.standard.style
    style.body.lineHeight = .natural
    let layout = try layoutFirstElement(of: "![a](a.png)", with: BoxRenderer(), style: style)
    #expect(layout.images.map(\.frame.minY) == [0])
    let line = try #require(layout.lines.first)
    #expect(line.bounds.maxY - 60 < -style.body.font.descender)
}

@Test(
    "An image stands alone when no text shares its line",
    arguments: [
        ("![a](a.png)", [true]),
        ("Text ![a](a.png)", [false]),
        ("![a](a.png)\nText ![b](b.png)", [true, false]),
        ("Text\\\n**![a](a.png)** ![b](b.png)", [true, true]),
        ("![a](a.png) `x`", [false]),
        ("- ![a](a.png)", [true]),
        ("# [![a](a.png)](b)", [true]),
    ]
)
func imagesWithoutTextStandAlone(source: String, isAlone: [Bool]) throws {
    let layout = try layoutFirstElement(of: source, with: BoxRenderer())
    #expect(layout.images.map(\.image.isAlone) == isAlone)
}

/// Gives each image a square box of a share of the height of a line.
private struct IconRenderer: MarkdownImageRenderer {
    var share: CGFloat

    nonisolated func size(
        of image: MarkdownImage,
        in context: MarkdownImageContext
    ) -> MarkdownImageSize {
        .fixed(CGSize(width: context.lineHeight * share, height: context.lineHeight * share))
    }

    func makeBody(image: MarkdownImage) -> some View {
        Color.clear
    }
}

@Test(
    "An image as high as its context's line height leaves its line as it is",
    arguments: TextSize.allCases
)
func iconsFitTheirLines(size: TextSize) throws {
    for share in [1, 0.5, 0.1] {
        let source = "Text ![a](a.png)"
        let renderer = IconRenderer(share: share)
        let layout = try layoutFirstElement(of: source, with: renderer, style: size.style)
        let text = try layoutFirstElement(of: "Text a", with: renderer, style: size.style)
        #expect(layout.lines.map(\.bounds.height) == text.lines.map(\.bounds.height))
        #expect(layout.lines.map(\.baseline) == text.lines.map(\.baseline))
        let box = try #require(layout.images.first).frame
        let line = try #require(layout.lines.first)
        let font = size.style.body.font
        #expect(abs(line.baseline - box.midY - (font.ascender + font.descender) / 2) < 1)
    }
}

@Test("A renderer receives the parts of an image without their marks")
func rendererReceivesTheParts() throws {
    let layout = try layoutFirstElement(
        of: "[![A *red*\ncat](a\\_b.png \"Tom &amp; Kit\")](https://example.com) ![](c.png)",
        with: BoxRenderer()
    )
    #expect(
        layout.images.map(\.image) == [
            MarkdownImage(
                source: "a_b.png",
                title: "Tom & Kit",
                alternativeText: "A red cat",
                linkDestination: "https://example.com"
            ),
            MarkdownImage(source: "c.png", alternativeText: ""),
        ]
    )
}

@Test("An image shows nothing while its address arrives")
func imageWaitsForItsAddress() throws {
    let source = "See ![a cat](https://example.com/cat.png)"
    let start = try layoutFirstElement(
        of: String(source.dropLast(9)),
        with: BoxRenderer(),
        isComplete: false
    )
    #expect(start.text == "See ")
    #expect(start.images.isEmpty)
    let end = try layoutFirstElement(of: source, with: BoxRenderer(), isComplete: false)
    #expect(end.text == "See \u{FFFC}")
    #expect(end.images.map(\.image.source) == ["https://example.com/cat.png"])
}
