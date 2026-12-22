@testable import RorkMarkdown
import Testing
import UIKit

/// Lays out the first block of a reply with the core.
private func layOutFirstBlock(
    of source: String,
    attachmentSizes: [UInt32: CGSize]
) throws -> CoreBlockLayout {
    let parser = try CoreParser()
    var consumer = PatchConsumer()
    consumer.append(source)
    for case .patch(let bytes) in [try parser.append(source[...]), try parser.finish()] {
        #expect(consumer.receive(bytes).outcome == .applied)
    }
    let block = try #require(consumer.blocks.first)
    let layout = try CoreBlockLayout(
        block: block,
        source: SourceSpan(Array(source.utf16)),
        style: TextSize.standard.style,
        width: LayoutSample.width,
        fonts: CoreFontState(),
        attachmentSizes: attachmentSizes
    )
    return try #require(layout)
}

/// Returns the UTF-16 offsets of the pictures in a reply's source.
private func pictureOffsets(in source: String) -> [UInt32] {
    source.utf16.enumerated().filter { $0.element == 0x21 }.map { UInt32($0.offset) }
}

@Test(
    "The box of a picture takes the picture's place in the text",
    arguments: [
        ("Öffne ![Symbol](a.png) jetzt.", false, []),
        (
            "- Öffne ~~[![Symbol](a.png)](https://example.com)~~ jetzt.", false,
            ["https://example.com"]
        ),
        ("> افتح ![رمز](a.png) الآن.", true, []),
    ]
)
func pictureBoxTakesThePlaceOfThePicture(
    source: String,
    isRightToLeft: Bool,
    linkDestinations: [String]
) throws {
    let identity = try #require(pictureOffsets(in: source).first)
    let size = CGSize(width: 40, height: 60)
    let layout = try layOutFirstBlock(of: source, attachmentSizes: [identity: size])
    #expect(layout.attachments.map(\.identity) == [identity])
    let box = try #require(layout.attachments.first).frame
    #expect(box.size == size)

    let line = try #require(layout.lines.first)
    #expect(layout.lines.count == 1)
    #expect(abs(box.maxY - line.baseline) < 0.01)
    #expect(line.bounds.minY <= box.minY)

    let offset = (layout.text as NSString).range(of: "\u{FFFC}").location
    #expect(layout.characterRange(at: CGPoint(x: box.midX, y: box.midY)) == offset..<(offset + 1))
    let before = layout.offset(closestTo: CGPoint(x: box.minX + 1, y: box.midY))
    #expect(before == (isRightToLeft ? offset + 1 : offset))
    #expect(
        layout.rectangles(lines: 0..<1, scale: 3).allSatisfy { !$0.frame.intersects(box) },
        "A strikethrough or an underline crosses the box."
    )
    #expect(layout.links.map(\.destination) == linkDestinations)
    for link in layout.links {
        #expect(link.frames.contains { $0.minX <= box.minX && $0.maxX >= box.maxX })
    }
}

@Test("Boxes wrap like words, and a picture without a size shows its alternative text")
func pictureBoxesWrap() throws {
    let source = "> é ![a](a.png) ![b](b.png) ![shown](c.png)\n>\n> ü ![d](d.png)"
    let offsets = pictureOffsets(in: source)
    let size = CGSize(width: 200, height: 100)
    let sizes = Dictionary(uniqueKeysWithValues: [0, 1, 3].map { (offsets[$0], size) })
    let layout = try layOutFirstBlock(of: source, attachmentSizes: sizes)
    #expect(layout.text == "é \u{FFFC} \u{FFFC} shown\nü \u{FFFC}")
    #expect(layout.attachments.map(\.identity) == [offsets[0], offsets[1], offsets[3]])
    #expect(layout.lines.count == 3)
    for (line, attachment) in zip(layout.lines, layout.attachments) {
        #expect(attachment.frame.size == size)
        #expect(line.bounds.minY <= attachment.frame.minY)
        #expect(attachment.frame.maxY <= line.bounds.maxY)
    }
}
