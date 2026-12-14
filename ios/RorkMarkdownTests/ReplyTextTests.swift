import CoreGraphics
import RorkMarkdown
import Testing
import UIKit

@MainActor
private func laidOutReply(_ text: String) async -> ReplyDocument {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: text, isComplete: true)
    await document.layout.laidOut()
    return document
}

private let mixedReply = """
    # Plan

    The first paragraph is long enough to wrap onto a second line at this width.

    - One
    - Two

    1. First
    2. Second

    > A quoted line

    ```
    let a = 1
    let b = 2
    ```
    """

@MainActor
@Test("Copied text keeps list markers and puts an empty line between blocks")
func copiedTextKeepsMarkersAndSeparatesBlocks() async throws {
    let reply = await laidOutReply(mixedReply).layout
    let start = try #require(reply.textStart)
    let end = try #require(reply.textEnd)
    #expect(
        reply.copiedText(from: start, to: end) == """
            Plan

            The first paragraph is long enough to wrap onto a second line at this width.

            •\tOne
            •\tTwo

            1.\tFirst
            2.\tSecond

            A quoted line

            let a = 1
            let b = 2
            """
    )
}

@MainActor
@Test("Moving a position by a distance and measuring the text up to it give the same distance")
func positionsAndDistancesAgree() async throws {
    let reply = await laidOutReply(mixedReply).layout
    let start = try #require(reply.textStart)
    let end = try #require(reply.textEnd)
    let total = reply.distance(from: start, to: end)
    for distance in 0...total {
        let position = try #require(reply.position(start, movedBy: distance))
        #expect(reply.distance(from: start, to: position) == distance)
        #expect(reply.distance(from: position, to: start) == -distance)
        #expect(reply.text(from: start, to: position).utf16.count == distance)
        #expect(reply.position(position, movedBy: -distance) == start)
    }
    #expect(reply.position(start, movedBy: total + 1) == nil)
    #expect(reply.position(start, movedBy: -1) == nil)
}

@MainActor
@Test("A point above or below the text finds the start or the end of the text")
func pointsOutsideTheTextFindItsEnds() async throws {
    let reply = await laidOutReply(mixedReply).layout
    #expect(reply.closestPosition(to: CGPoint(x: 0, y: -40)) == reply.textStart)
    #expect(
        reply.closestPosition(to: CGPoint(x: LayoutSample.width, y: reply.height + 400))
            == reply.textEnd
    )
}

@MainActor
@Test("A selection keeps its text while the reply streams and ends when other text replaces it")
func selectionFollowsStreamingAndEndsOnReplacement() async throws {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: "First paragraph here.\n\nSecond", isComplete: false)
    await document.layout.laidOut()
    let unit = try #require(document.layout.firstUnit)
    let start = ReplyTextPosition(unit: unit.id, offset: 6)
    let end = ReplyTextPosition(unit: unit.id, offset: 15)
    #expect(document.layout.text(from: start, to: end) == "paragraph")

    document.update(text: "First paragraph here.\n\nSecond paragraph grows", isComplete: false)
    await document.layout.laidOut()
    #expect(document.layout.text(from: start, to: end) == "paragraph")

    document.update(text: "Something else", isComplete: true)
    await document.layout.laidOut()
    #expect(document.layout.resolve(start) == nil)
}

@MainActor
@Test("Moving or extending by one character steps over a whole emoji or accented letter")
func characterStepsKeepGraphemeClusters() async throws {
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.reply = await laidOutReply("👍🏾e\u{301}x").layout
    let start = surface.beginningOfDocument
    let thumb = try #require(surface.characterRange(byExtending: start, in: .right))
    #expect(surface.text(in: thumb) == "👍🏾")
    let afterAccent = try #require(surface.position(from: thumb.end, in: .right, offset: 1))
    #expect(surface.offset(from: start, to: afterAccent) == 6)
    let accent = try #require(surface.characterRange(byExtending: afterAccent, in: .left))
    #expect(surface.text(in: accent) == "e\u{301}")
    let back = try #require(surface.position(from: afterAccent, in: .left, offset: 2))
    #expect(surface.offset(from: start, to: back) == 0)
}

@MainActor
@Test("A letter followed by a zero-width non-joiner moves as one character")
func characterStepsFollowSwiftClusters() async throws {
    let reply = await laidOutReply("می\u{200C}خواهم").layout
    let start = try #require(reply.textStart)
    let moved = try #require(reply.position(start, movedByCharacters: 2))
    #expect(reply.distance(from: start, to: moved) == 3)
    #expect(reply.position(moved, movedByCharacters: -1) == reply.position(start, movedBy: 1))
}

@MainActor
@Test("A point on either half of a letter finds that letter")
func pointsFindTheLetterUnderThem() async throws {
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.reply = await laidOutReply("Word\n\nNext").layout
    let start = surface.beginningOfDocument
    func character(at fraction: CGFloat, from offset: Int) throws -> String? {
        let leading = try #require(surface.position(from: start, offset: offset))
        let trailing = try #require(surface.position(from: start, offset: offset + 1))
        let left = surface.caretRect(for: leading)
        let right = surface.caretRect(for: trailing)
        let point = CGPoint(x: left.midX + (right.midX - left.midX) * fraction, y: left.midY)
        return surface.characterRange(at: point).flatMap { surface.text(in: $0) }
    }
    #expect(try character(at: 0.2, from: 0) == "W")
    #expect(try character(at: 0.8, from: 0) == "W")
    #expect(try character(at: 0.8, from: 3) == "d")
}

@MainActor
@Test("A selection that ends inside a character after the reply streams covers the character")
func selectionCoversStreamedCharacter() async throws {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: "Hi 👩", isComplete: false)
    await document.layout.laidOut()
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.reply = document.layout
    let start = try #require(surface.position(from: surface.beginningOfDocument, offset: 3))
    surface.selectedTextRange = surface.textRange(from: start, to: surface.endOfDocument)

    document.update(text: "Hi 👩\u{200D}🚀", isComplete: false)
    await document.layout.laidOut()
    let selected = try #require(surface.selectedTextRange)
    #expect(surface.text(in: selected) == "👩\u{200D}🚀")
}

@MainActor
@Test("A selection ends when the reply changes the text before it")
func selectionEndsWhenTextBeforeItChanges() async throws {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: "Go <https://example.com", isComplete: false)
    await document.layout.laidOut()
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.reply = document.layout
    let start = try #require(surface.position(from: surface.beginningOfDocument, offset: 12))
    let end = try #require(surface.position(from: start, offset: 7))
    surface.selectedTextRange = surface.textRange(from: start, to: end)
    let selected = try #require(surface.selectedTextRange)
    #expect(surface.text(in: selected) == "example")

    document.update(text: "Go <https://example.com>!", isComplete: false)
    await document.layout.laidOut()
    #expect(surface.selectedTextRange.flatMap { surface.text(in: $0) } == nil)
}

@MainActor
@Test(
    "A code block scrolled sideways keeps its selection inside its card and maps points to the code under them"
)
func scrolledCodeKeepsSelectionInsideItsCard() async throws {
    let line = String(repeating: "let total = rain.reduce(0, +) ", count: 4)
    let reply = await laidOutReply("Intro.\n\n```swift\n\(line)\nlet b = 2\n```").layout
    let bounds = CGRect(x: 0, y: 0, width: LayoutSample.width, height: reply.height)
    let block = try #require(reply.codeBlocks(in: bounds).first)
    let border = try #require(TextSize.standard.style.codeBlockBackground).borderWidth
    let card = block.frame.insetBy(dx: border, dy: 0)
    let scrollRange = block.contentWidth - block.frame.width
    #expect(scrollRange > 0)
    let start = try #require(reply.textStart)
    let end = try #require(reply.textEnd)
    var positions: [ReplyTextPosition] = []
    for offset in [0, scrollRange / 2, scrollRange] {
        let rects = reply.selectionRects(from: start, to: end, scrolledBy: [block.id: offset])
            .map(\.rect)
            .filter { $0.minY >= block.frame.minY && $0.maxY <= block.frame.maxY }
        let firstLine = try #require(rects.first)
        for rect in rects {
            #expect(rect.minX >= card.minX && rect.maxX <= card.maxX)
        }
        let point = CGPoint(x: block.frame.midX, y: firstLine.midY)
        positions.append(
            try #require(reply.closestPosition(to: point, scrolledBy: [block.id: offset]))
        )
    }
    #expect(reply.distance(from: positions[0], to: positions[1]) > 0)
    #expect(reply.distance(from: positions[1], to: positions[2]) > 0)
}

@MainActor
@Test("Moving up or down in a code block keeps a hidden column and stops at the block's lines")
func lineMovesKeepHiddenCodeColumn() async throws {
    let line = String(repeating: "abcdefghij", count: 10)
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.reply = await laidOutReply("```\n\(line)\n\(line)\n```").layout
    let start = try #require(surface.position(from: surface.beginningOfDocument, offset: 60))
    let below = try #require(surface.position(from: start, in: .down, offset: 1))
    #expect(surface.offset(from: start, to: below) == 101)
    let above = try #require(surface.position(from: below, in: .up, offset: 1))
    #expect(surface.offset(from: start, to: above) == 0)
    #expect(surface.position(from: below, in: .down, offset: 1) == nil)
    #expect(surface.position(from: start, in: .up, offset: 1) == nil)
}

@MainActor
@Test("Moving up more lines than a wrapped paragraph has finds no position")
func lineMovesCountWrappedLines() async throws {
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.reply = await laidOutReply("short " + String(repeating: "M", count: 22)).layout
    let end = surface.endOfDocument
    #expect(
        surface.caretRect(for: end).minY > surface.caretRect(for: surface.beginningOfDocument).minY
    )
    #expect(surface.position(from: end, in: .up, offset: 1) != nil)
    #expect(surface.position(from: end, in: .up, offset: 2) == nil)
}

@MainActor
@Test("Moving by no lines keeps the position at a change of direction")
func zeroLineMoveKeepsPosition() async throws {
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.reply = await laidOutReply("abc \u{05D0}\u{05D1}\u{05D2}\u{05D3} def").layout
    let start = try #require(surface.position(from: surface.beginningOfDocument, offset: 8))
    let moved = try #require(surface.position(from: start, in: .down, offset: 0))
    #expect(surface.offset(from: start, to: moved) == 0)
}
