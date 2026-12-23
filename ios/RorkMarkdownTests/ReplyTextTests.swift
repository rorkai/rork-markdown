import CoreGraphics
import RorkMarkdown
import Testing
import UIKit

/// The engine that lays out the text of a reply in a test.
enum TextEngine: CaseIterable, CustomTestStringConvertible {
    case textKit
    case core

    /// The value of ``ReplyLayout/laysOutTextWithCore`` that picks the engine.
    var laysOutTextWithCore: Bool {
        self == .core
    }

    var testDescription: String {
        self == .core ? "the core" : "TextKit 2"
    }
}

@MainActor
private func laidOutReply(_ text: String, engine: TextEngine) async -> ReplyDocument {
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: engine.laysOutTextWithCore
    )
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
@Test(
    "Copied text keeps list markers and puts an empty line between blocks",
    arguments: TextEngine.allCases
)
func copiedTextKeepsMarkersAndSeparatesBlocks(engine: TextEngine) async throws {
    let reply = await laidOutReply(mixedReply, engine: engine).layout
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
@Test("Copied tasks keep their boxes", arguments: TextEngine.allCases)
func copiedTasksKeepTheirBoxes(engine: TextEngine) async throws {
    let source = "- [x] one\n- [ ] $x$\n  - two\n    1. [X] three\n- four"
    let reply = await laidOutReply(source, engine: engine).layout
    let start = try #require(reply.textStart)
    let end = try #require(reply.textEnd)
    let copy = "\u{2611}\tone\n\u{2610}\t$x$\n◦\ttwo\n\u{2611}\tthree\n•\tfour"
    #expect(reply.copiedText(from: start, to: end) == copy)
    let first = try #require(reply.position(start, movedBy: 1))
    #expect(reply.copiedText(from: first, to: end) == String(copy.dropFirst(2)))
}

@MainActor
@Test(
    "Moving a position by a distance and measuring the text up to it give the same distance",
    arguments: TextEngine.allCases
)
func positionsAndDistancesAgree(engine: TextEngine) async throws {
    let reply = await laidOutReply(mixedReply, engine: engine).layout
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
@Test(
    "A point above or below the text finds the start or the end of the text",
    arguments: TextEngine.allCases
)
func pointsOutsideTheTextFindItsEnds(engine: TextEngine) async throws {
    let reply = await laidOutReply(mixedReply, engine: engine).layout
    #expect(reply.closestPosition(to: CGPoint(x: 0, y: -40)) == reply.textStart)
    #expect(
        reply.closestPosition(to: CGPoint(x: LayoutSample.width, y: reply.height + 400))
            == reply.textEnd
    )
}

@MainActor
@Test(
    "A selection keeps its text while the reply streams and ends when other text replaces it",
    arguments: TextEngine.allCases
)
func selectionFollowsStreamingAndEndsOnReplacement(engine: TextEngine) async throws {
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: engine.laysOutTextWithCore
    )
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
@Test(
    "Moving or extending by one character steps over a whole emoji or accented letter",
    arguments: TextEngine.allCases
)
func characterStepsKeepGraphemeClusters(engine: TextEngine) async throws {
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.reply = await laidOutReply("👍🏾e\u{301}x", engine: engine).layout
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
@Test(
    "A letter followed by a zero-width non-joiner moves as one character",
    arguments: TextEngine.allCases
)
func zeroWidthNonJoinerMovesWithItsLetter(engine: TextEngine) async throws {
    let reply = await laidOutReply("می\u{200C}خواهم", engine: engine).layout
    let start = try #require(reply.textStart)
    let moved = try #require(reply.position(start, movedByCharacters: 2))
    #expect(reply.distance(from: start, to: moved) == 3)
    #expect(reply.position(moved, movedByCharacters: -1) == reply.position(start, movedBy: 1))
}

@MainActor
@Test("A point on either half of a letter finds that letter", arguments: TextEngine.allCases)
func pointsFindTheLetterUnderThem(engine: TextEngine) async throws {
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.reply = await laidOutReply("Word\n\nNext", engine: engine).layout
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

/// The tests that select text in a view.
///
/// They run one at a time, because the view that holds a selection is one for the whole
/// process, and a view decides from it whether the reader holds its scroll view.
@Suite(.serialized)
@MainActor
struct SelectionTests {
    @Test(
        "A selection that ends inside a character after the reply streams covers the character",
        arguments: TextEngine.allCases
    )
    func selectionCoversStreamedCharacter(engine: TextEngine) async throws {
        let document = ReplyDocument(
            width: LayoutSample.width,
            style: TextSize.standard.style,
            laysOutTextWithCore: engine.laysOutTextWithCore
        )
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

    @Test(
        "A selection ends when the reply changes the text before it",
        arguments: TextEngine.allCases
    )
    func selectionEndsWhenTextBeforeItChanges(engine: TextEngine) async throws {
        let document = ReplyDocument(
            width: LayoutSample.width,
            style: TextSize.standard.style,
            laysOutTextWithCore: engine.laysOutTextWithCore
        )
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

    @Test("UIKit puts the round ends of handles outside a view on top of the views around it")
    func roundEndsOutsideTheViewAreOnTop() async throws {
        let frames = Frames()
        let document = ReplyDocument(
            width: LayoutSample.width,
            style: TextSize.standard.style,
            nextFrame: { frames.schedule($0) }
        )
        document.update(text: "One line", isComplete: true)
        await document.layout.laidOut()
        let window = try makeWindow()
        let scrollView = UIScrollView(frame: window.bounds)
        window.addSubview(scrollView)
        window.isHidden = false
        let surface = MarkdownSurfaceView(frame: .zero)
        surface.reply = document.layout
        surface.allowsTextSelection = true
        surface.frame = CGRect(
            x: 20,
            y: 100,
            width: LayoutSample.width,
            height: surface.intrinsicContentSize.height
        )
        scrollView.addSubview(surface)
        frames.run()
        surface.layoutIfNeeded()
        #expect(scrollView.subviews.last === surface)
        let display = try #require(
            surface.interactions.compactMap { $0 as? UITextSelectionDisplayInteraction }.first
        )
        display.isActivated = true
        surface.inputDelegate?.selectionWillChange(surface)
        surface.selectedTextRange = surface.textRange(
            from: surface.beginningOfDocument,
            to: surface.endOfDocument
        )
        surface.inputDelegate?.selectionDidChange(surface)
        frames.run()

        #expect(scrollView.subviews.drop { $0 !== surface }.count == 3)
    }
}

@MainActor
@Test(
    "A long selection gives UIKit only its rectangles near the visible part of the view",
    arguments: TextEngine.allCases
)
func longSelectionGivesRectanglesNearScreen(engine: TextEngine) async throws {
    let english = Array(repeating: "word", count: 1_500).joined(separator: " ")
    let arabic = Array(repeating: "كلمة", count: 1_000).joined(separator: " ")
    let list = (1...40).map { "- Item \($0) of the list" }.joined(separator: "\n")
    let rows = (1...40).map { "| Row \($0) | \($0 * 7) |" }
    let table = (["| Name | Value |", "|---|---|"] + rows).joined(separator: "\n")
    let code = (1...60).map { "let value\($0) = \($0)" }.joined(separator: "\n")
    let blocks = [english, arabic, list, table, "```swift\n\(code)\n```", english]
    let reply = await laidOutReply(blocks.joined(separator: "\n\n"), engine: engine).layout
    let window = try makeWindow()
    let scrollView = UIScrollView(frame: window.bounds)
    window.addSubview(scrollView)
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: reply.height)
    )
    surface.reply = reply
    scrollView.addSubview(surface)
    scrollView.contentSize = surface.frame.size
    let start = try #require(reply.textStart)
    let end = try #require(reply.textEnd)
    let all = reply.selectionRects(from: start, to: end).map(\.rect)
    let startCaret = try #require(reply.caretRect(at: start))
    let endCaret = try #require(reply.caretRect(at: end))
    let startMark = CGRect(
        x: startCaret.minX,
        y: startCaret.minY,
        width: 0,
        height: startCaret.height
    )
    let endMark = CGRect(x: endCaret.minX, y: endCaret.minY, width: 0, height: endCaret.height)
    let whole = try #require(
        surface.textRange(from: surface.beginningOfDocument, to: surface.endOfDocument)
    )
    let screen = scrollView.bounds.height
    let bottom = reply.height - screen
    for top in Array(stride(from: 0, to: bottom, by: screen / 6)) + [bottom] {
        scrollView.contentOffset.y = top
        let visible = scrollView.bounds
        let rects = surface.selectionRects(for: whole)
        try #require(rects.count > 2)
        var shown = rects.map(\.rect)
        if shown.first != all.first {
            let head = shown.removeFirst()
            #expect(head == startMark, "At \(top)")
        }
        if shown.last != all.last {
            let tail = shown.removeLast()
            #expect(tail == endMark, "At \(top)")
        }
        let lead = try #require(shown.first)
        let first = try #require(all.firstIndex(of: lead))
        let run = Array(all[first..<min(all.count, first + shown.count)])
        #expect(shown == run, "At \(top)")
        let missing = all.filter { rect in rect.intersects(visible) && !shown.contains(rect) }
        #expect(missing.isEmpty, "At \(top)")
        let near = visible.insetBy(dx: 0, dy: -screen)
        #expect(shown.allSatisfy { $0.intersects(near) }, "At \(top)")
        #expect(
            rects.map(\.containsStart) == [true] + Array(repeating: false, count: rects.count - 1)
        )
        #expect(
            rects.map(\.containsEnd) == Array(repeating: false, count: rects.count - 1) + [true]
        )
    }
}

@MainActor
@Test(
    "A selection that ends next to the area but outside it keeps a mark at both of its ends",
    arguments: TextEngine.allCases
)
func selectionNextToAreaKeepsBothEnds(engine: TextEngine) async throws {
    let reply = await laidOutReply(
        Array(repeating: "word", count: 400).joined(separator: " "),
        engine: engine
    )
    .layout
    let textStart = try #require(reply.textStart)
    let textEnd = try #require(reply.textEnd)
    let lines = reply.selectionRects(from: textStart, to: textEnd).map(\.rect)
    try #require(lines.count > 10)
    let fifth = try #require(reply.closestPosition(to: CGPoint(x: lines[4].minX, y: lines[4].midY)))
    func mark(_ position: ReplyTextPosition) throws -> CGRect {
        let caret = try #require(reply.caretRect(at: position))
        return CGRect(x: caret.minX, y: caret.minY, width: 0, height: caret.height)
    }
    func area(_ top: Int, _ bottom: Int) -> CGRect {
        CGRect(x: 0, y: lines[top].midY, width: LayoutSample.width, height: 0)
            .union(CGRect(x: 0, y: lines[bottom].midY, width: LayoutSample.width, height: 0))
    }
    let below = reply.selectionRects(from: fifth, to: textEnd, in: area(0, 3))
    #expect(below.map(\.rect) == [try mark(fifth), try mark(textEnd)])
    let above = reply.selectionRects(from: textStart, to: fifth, in: area(4, 8))
    #expect(above.map(\.rect) == [try mark(textStart), try mark(fifth)])
}

@MainActor
@Test(
    "Each script in the corpus gets the same selection rectangles in an area as in the whole",
    arguments: TextEngine.allCases
)
func areaSelectionMatchesWholeOverCorpus(engine: TextEngine) async throws {
    for (name, text) in try LayoutSamples.corpus() {
        for width in [CGFloat(120), 150, 180] {
            let document = ReplyDocument(
                width: width,
                style: TextSize.largest.style,
                laysOutTextWithCore: engine.laysOutTextWithCore
            )
            document.update(text: text, isComplete: true)
            await document.layout.laidOut()
            let reply = document.layout
            let start = try #require(reply.textStart)
            let end = try #require(reply.textEnd)
            let all = reply.selectionRects(from: start, to: end).map(\.rect)
            for top in stride(from: -400, to: reply.height, by: 37) {
                let area = CGRect(x: 0, y: top, width: width, height: 1_600)
                let shown = reply.selectionRects(from: start, to: end, in: area).map(\.rect)
                let missing = all.filter {
                    area.insetBy(dx: 0, dy: 2).intersects($0) && !shown.contains($0)
                }
                #expect(missing.isEmpty, "\(name) at \(width) points wide from \(top)")
            }
        }
    }
}

@MainActor
@Test(
    "A code block scrolled sideways keeps its selection inside its card and maps points to the code under them",
    arguments: TextEngine.allCases
)
func scrolledCodeKeepsSelectionInsideItsCard(engine: TextEngine) async throws {
    let line = String(repeating: "let total = rain.reduce(0, +) ", count: 4)
    let reply = await laidOutReply("Intro.\n\n```swift\n\(line)\nlet b = 2\n```", engine: engine)
        .layout
    let bounds = CGRect(x: 0, y: 0, width: LayoutSample.width, height: reply.height)
    let block = try #require(reply.cards(in: bounds).first)
    let border = try #require(TextSize.standard.style.codeBlockBackground).borderWidth
    let card = block.frame.insetBy(dx: border, dy: 0)
    let scrollRange = block.content.upperBound - block.frame.width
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
@Test(
    "Moving up or down in a code block keeps a hidden column and stops at the block's lines",
    arguments: TextEngine.allCases
)
func lineMovesKeepHiddenCodeColumn(engine: TextEngine) async throws {
    let line = String(repeating: "abcdefghij", count: 10)
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.reply = await laidOutReply("```\n\(line)\n\(line)\n```", engine: engine).layout
    let start = try #require(surface.position(from: surface.beginningOfDocument, offset: 60))
    let below = try #require(surface.position(from: start, in: .down, offset: 1))
    #expect(surface.offset(from: start, to: below) == 101)
    let above = try #require(surface.position(from: below, in: .up, offset: 1))
    #expect(surface.offset(from: start, to: above) == 0)
    #expect(surface.position(from: below, in: .down, offset: 1) == nil)
    #expect(surface.position(from: start, in: .up, offset: 1) == nil)
}

@MainActor
@Test(
    "Moving up more lines than a wrapped paragraph has finds no position",
    arguments: TextEngine.allCases
)
func lineMovesCountWrappedLines(engine: TextEngine) async throws {
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.reply = await laidOutReply("short " + String(repeating: "M", count: 22), engine: engine)
        .layout
    let end = surface.endOfDocument
    #expect(
        surface.caretRect(for: end).minY > surface.caretRect(for: surface.beginningOfDocument).minY
    )
    #expect(surface.position(from: end, in: .up, offset: 1) != nil)
    #expect(surface.position(from: end, in: .up, offset: 2) == nil)
}

@MainActor
@Test(
    "Moving by no lines keeps the position at a change of direction",
    arguments: TextEngine.allCases
)
func zeroLineMoveKeepsPosition(engine: TextEngine) async throws {
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.reply = await laidOutReply("abc \u{05D0}\u{05D1}\u{05D2}\u{05D3} def", engine: engine)
        .layout
    let start = try #require(surface.position(from: surface.beginningOfDocument, offset: 8))
    let moved = try #require(surface.position(from: start, in: .down, offset: 0))
    #expect(surface.offset(from: start, to: moved) == 0)
}

@MainActor
@Test(
    "Moving up or down by a line from any place in a wrapped paragraph lands on the line beside it",
    arguments: TextEngine.allCases
)
func lineMovesLandBesideTheirLine(engine: TextEngine) async throws {
    for width in stride(from: CGFloat(100), through: 200, by: 10) {
        let document = ReplyDocument(
            width: width,
            style: TextSize.standard.style,
            laysOutTextWithCore: engine.laysOutTextWithCore
        )
        document.update(text: "- one two three four five six seven", isComplete: true)
        await document.layout.laidOut()
        let surface = MarkdownSurfaceView(frame: .zero)
        surface.reply = document.layout
        let start = surface.beginningOfDocument
        let length = surface.offset(from: start, to: surface.endOfDocument)
        for offset in 0...length {
            let position = try #require(surface.position(from: start, offset: offset))
            let line = surface.caretRect(for: position).midY
            if let above = surface.position(from: position, in: .up, offset: 1) {
                #expect(surface.caretRect(for: above).midY < line, "Up from \(offset) at \(width)")
            }
            if let below = surface.position(from: position, in: .down, offset: 1) {
                #expect(
                    surface.caretRect(for: below).midY > line,
                    "Down from \(offset) at \(width)"
                )
            }
        }
    }
}

@MainActor
@Test(
    "Moving down onto a line that starts inside a character lands after that character",
    arguments: [("a \u{0301}b", 10.0, 1), ("a \u{200D}bcdefghij", 60.0, 0)]
)
func lineMoveOntoALineInsideACharacterLandsAfterIt(
    text: String,
    width: CGFloat,
    from offset: Int
) async throws {
    let document = ReplyDocument(
        width: width,
        style: TextSize.standard.style,
        laysOutTextWithCore: true
    )
    document.update(text: text, isComplete: true)
    await document.layout.laidOut()
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.reply = document.layout
    let unit = try #require(document.layout.allUnits().first)
    try #require(unit.layout.lines.count >= 2)
    try #require(unit.layout.start(ofLine: 1) == 2)
    let start = surface.beginningOfDocument
    let position = try #require(surface.position(from: start, offset: offset))
    let below = try #require(surface.position(from: position, in: .down, offset: 1))
    #expect(surface.offset(from: start, to: below) == 3)
}

@MainActor
@Test("Moving up past a line that starts inside a character lands before that character")
func lineMoveUpPastALineInsideACharacterLandsBeforeIt() async throws {
    let document = ReplyDocument(
        width: 10,
        style: TextSize.standard.style,
        laysOutTextWithCore: true
    )
    document.update(text: "a \u{0301}b", isComplete: true)
    await document.layout.laidOut()
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.reply = document.layout
    let unit = try #require(document.layout.allUnits().first)
    try #require(unit.layout.lines.count == 3)
    let start = surface.beginningOfDocument
    let position = try #require(surface.position(from: start, offset: 3))
    let above = try #require(surface.position(from: position, in: .up, offset: 1))
    #expect(surface.offset(from: start, to: above) == 1)
}

@MainActor
@Test("Extending from a line start inside a character takes the whole character")
func characterExtensionFromALineStartInsideACharacterTakesItWhole() async throws {
    let document = ReplyDocument(
        width: 60,
        style: TextSize.standard.style,
        laysOutTextWithCore: true
    )
    document.update(text: "a \u{200D}bcdefghij", isComplete: true)
    await document.layout.laidOut()
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.reply = document.layout
    let unit = try #require(document.layout.allUnits().first)
    try #require(unit.layout.lines.count > 1)
    let start = surface.beginningOfDocument
    let inside = try #require(surface.position(from: start, offset: 2))
    for direction in [UITextLayoutDirection.left, .right] {
        let range = try #require(surface.characterRange(byExtending: inside, in: direction))
        #expect(surface.offset(from: start, to: range.start) == 1)
        #expect(surface.offset(from: start, to: range.end) == 3)
    }
}

@MainActor
@Test("Line moves from the end of a lone line separator start on the line after it")
func lineMovesStartOnTheLineAfterALoneLineSeparator() async throws {
    var style = TextSize.standard.style
    style.body.font = .systemFont(ofSize: 48)
    let document = ReplyDocument(width: 300, style: style, laysOutTextWithCore: true)
    document.update(text: "\u{2028}", isComplete: true)
    await document.layout.laidOut()
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.reply = document.layout
    let unit = try #require(document.layout.allUnits().first)
    try #require(unit.layout is CoreBlockLayout && unit.layout.lines.count == 2)
    let start = surface.beginningOfDocument
    let end = surface.endOfDocument
    let above = try #require(surface.position(from: end, in: .up, offset: 1))
    #expect(surface.offset(from: start, to: above) == 0)
    #expect(surface.position(from: end, in: .down, offset: 1) == nil)
}
