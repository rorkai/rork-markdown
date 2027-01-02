import CoreGraphics
import RorkMarkdown
import Testing
import UIKit

@MainActor
private func makeStorage(_ text: String) async -> DocumentStorage {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style
    )
    document.update(text: text, isComplete: true)
    await document.layout.waitForLayout()
    return document
}

private let mixedText = """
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
    "Copied text keeps list markers and puts an empty line between blocks"
)
func copiedTextKeepsMarkersAndSeparatesBlocks() async throws {
    let layout = await makeStorage(mixedText).layout
    let start = try #require(layout.textStart)
    let end = try #require(layout.textEnd)
    #expect(
        layout.copy(from: start, to: end).plainText == """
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
@Test("Copied tasks keep their boxes")
func copiedTasksKeepTheirBoxes() async throws {
    let source = "- [x] one\n- [ ] $x$\n  - two\n    1. [X] three\n- four"
    let layout = await makeStorage(source).layout
    let start = try #require(layout.textStart)
    let end = try #require(layout.textEnd)
    let copy = "\u{2611}\tone\n\u{2610}\t$x$\n◦\ttwo\n\u{2611}\tthree\n•\tfour"
    #expect(layout.copy(from: start, to: end).plainText == copy)
    let first = try #require(layout.position(start, movedBy: 1))
    #expect(layout.copy(from: first, to: end).plainText == String(copy.dropFirst(2)))
}

@MainActor
@Test(
    "Moving a position by a distance and measuring the text up to it give the same distance"
)
func positionsAndDistancesAgree() async throws {
    let layout = await makeStorage(mixedText).layout
    let start = try #require(layout.textStart)
    let end = try #require(layout.textEnd)
    let total = layout.distance(from: start, to: end)
    for distance in 0...total {
        let position = try #require(layout.position(start, movedBy: distance))
        #expect(layout.distance(from: start, to: position) == distance)
        #expect(layout.distance(from: position, to: start) == -distance)
        #expect(layout.text(from: start, to: position).utf16.count == distance)
        #expect(layout.position(position, movedBy: -distance) == start)
    }
    #expect(layout.position(start, movedBy: total + 1) == nil)
    #expect(layout.position(start, movedBy: -1) == nil)
}

@MainActor
@Test(
    "A point above or below the text finds the start or the end of the text"
)
func pointsOutsideTheTextFindItsEnds() async throws {
    let layout = await makeStorage(mixedText).layout
    #expect(layout.closestPosition(to: CGPoint(x: 0, y: -40)) == layout.textStart)
    #expect(
        layout.closestPosition(to: CGPoint(x: LayoutSample.width, y: layout.height + 400))
            == layout.textEnd
    )
}

@MainActor
@Test(
    "A selection keeps its text while the document streams and ends when other text replaces it"
)
func selectionFollowsStreamingAndEndsOnReplacement() async throws {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style
    )
    document.update(text: "First paragraph here.\n\nSecond", isComplete: false)
    await document.layout.waitForLayout()
    let fragment = try #require(document.layout.firstFragment)
    let start = DocumentTextPosition(fragment: fragment.id, offset: 6)
    let end = DocumentTextPosition(fragment: fragment.id, offset: 15)
    #expect(document.layout.text(from: start, to: end) == "paragraph")

    document.update(text: "First paragraph here.\n\nSecond paragraph grows", isComplete: false)
    await document.layout.waitForLayout()
    #expect(document.layout.text(from: start, to: end) == "paragraph")

    document.update(text: "Something else", isComplete: true)
    await document.layout.waitForLayout()
    #expect(document.layout.resolve(start) == nil)
}

@MainActor
@Test(
    "Moving or extending by one character steps over a whole emoji or accented letter"
)
func characterStepsKeepGraphemeClusters() async throws {
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.layout = await makeStorage("👍🏾e\u{301}x").layout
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
    "A letter followed by a zero-width non-joiner moves as one character"
)
func zeroWidthNonJoinerMovesWithItsLetter() async throws {
    let layout = await makeStorage("می\u{200C}خواهم").layout
    let start = try #require(layout.textStart)
    let moved = try #require(layout.position(start, movedByCharacters: 2))
    #expect(layout.distance(from: start, to: moved) == 3)
    #expect(layout.position(moved, movedByCharacters: -1) == layout.position(start, movedBy: 1))
}

@MainActor
@Test("A point on either half of a letter finds that letter")
func pointsFindTheLetterUnderThem() async throws {
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.layout = await makeStorage("Word\n\nNext").layout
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
    @Test("A checked task keeps the selection in another block and the elements of VoiceOver")
    func checkedTaskKeepsSelectionAndElements() async throws {
        let text = "- [ ] Milk\n- [ ] Bread\n\nThen cook"
        let hosted = try await HostedSurface(text: text)
        let surface = hosted.surface
        surface.allowsTextSelection = true
        let end = surface.endOfDocument
        let start = try #require(surface.position(from: end, offset: -4))
        surface.selectedTextRange = surface.textRange(from: start, to: end)
        func elements() -> [UIAccessibilityElement] {
            (surface.accessibilityElements ?? []).compactMap { $0 as? UIAccessibilityElement }
        }
        let before = elements()
        #expect(before.map(\.accessibilityValue) == ["not checked", "not checked", nil])

        await hosted.update(text: text.replacing("[ ] Bread", with: "[x] Bread"), isComplete: true)
        #expect(surface.selectedTextRange.flatMap(surface.text(in:)) == "cook")
        let after = elements()
        #expect(after.elementsEqual(before, by: ===))
        #expect(after.map(\.accessibilityValue) == ["not checked", "checked", nil])
    }

    @Test(
        "A selection that ends inside a character after the document streams covers the character"
    )
    func selectionCoversStreamedCharacter() async throws {
        let document = DocumentStorage(
            width: LayoutSample.width,
            style: TextSize.standard.style
        )
        document.update(text: "Hi 👩", isComplete: false)
        await document.layout.waitForLayout()
        let surface = MarkdownSurfaceView(frame: .zero)
        surface.layout = document.layout
        let start = try #require(surface.position(from: surface.beginningOfDocument, offset: 3))
        surface.selectedTextRange = surface.textRange(from: start, to: surface.endOfDocument)

        document.update(text: "Hi 👩\u{200D}🚀", isComplete: false)
        await document.layout.waitForLayout()
        let selected = try #require(surface.selectedTextRange)
        #expect(surface.text(in: selected) == "👩\u{200D}🚀")
    }

    @Test(
        "A selection ends when the document changes the text before it"
    )
    func selectionEndsWhenTextBeforeItChanges() async throws {
        let document = DocumentStorage(
            width: LayoutSample.width,
            style: TextSize.standard.style
        )
        document.update(text: "Go <https://example.com", isComplete: false)
        await document.layout.waitForLayout()
        let surface = MarkdownSurfaceView(frame: .zero)
        surface.layout = document.layout
        let start = try #require(surface.position(from: surface.beginningOfDocument, offset: 12))
        let end = try #require(surface.position(from: start, offset: 7))
        surface.selectedTextRange = surface.textRange(from: start, to: end)
        let selected = try #require(surface.selectedTextRange)
        #expect(surface.text(in: selected) == "example")

        document.update(text: "Go <https://example.com>!", isComplete: false)
        await document.layout.waitForLayout()
        #expect(surface.selectedTextRange.flatMap { surface.text(in: $0) } == nil)
    }

    @Test("UIKit puts the round ends of handles outside a view on top of the views around it")
    func roundEndsOutsideTheViewAreOnTop() async throws {
        let frames = Frames()
        let document = DocumentStorage(
            width: LayoutSample.width,
            style: TextSize.standard.style,
            nextFrame: { frames.schedule($0) }
        )
        document.update(text: "One line", isComplete: true)
        await document.layout.waitForLayout()
        let window = try makeWindow()
        let scrollView = UIScrollView(frame: window.bounds)
        window.addSubview(scrollView)
        window.isHidden = false
        let surface = MarkdownSurfaceView(frame: .zero)
        surface.layout = document.layout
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
    "A long selection gives UIKit only its rectangles near the visible part of the view"
)
func longSelectionGivesRectanglesNearScreen() async throws {
    let english = Array(repeating: "word", count: 1_500).joined(separator: " ")
    let arabic = Array(repeating: "كلمة", count: 1_000).joined(separator: " ")
    let list = (1...40).map { "- Item \($0) of the list" }.joined(separator: "\n")
    let rows = (1...40).map { "| Row \($0) | \($0 * 7) |" }
    let table = (["| Name | Value |", "|---|---|"] + rows).joined(separator: "\n")
    let code = (1...60).map { "let value\($0) = \($0)" }.joined(separator: "\n")
    let blocks = [english, arabic, list, table, "```swift\n\(code)\n```", english]
    let layout = await makeStorage(blocks.joined(separator: "\n\n")).layout
    let window = try makeWindow()
    let scrollView = UIScrollView(frame: window.bounds)
    window.addSubview(scrollView)
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: layout.height)
    )
    surface.layout = layout
    scrollView.addSubview(surface)
    scrollView.contentSize = surface.frame.size
    let start = try #require(layout.textStart)
    let end = try #require(layout.textEnd)
    let all = layout.selectionRects(from: start, to: end).map(\.rect)
    let startCaret = try #require(layout.caretRect(at: start))
    let endCaret = try #require(layout.caretRect(at: end))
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
    let bottom = layout.height - screen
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
    "A selection that ends next to the area but outside it keeps a mark at both of its ends"
)
func selectionNextToAreaKeepsBothEnds() async throws {
    let layout = await makeStorage(
        Array(repeating: "word", count: 400).joined(separator: " ")
    )
    .layout
    let textStart = try #require(layout.textStart)
    let textEnd = try #require(layout.textEnd)
    let lines = layout.selectionRects(from: textStart, to: textEnd).map(\.rect)
    try #require(lines.count > 10)
    let fifth = try #require(
        layout.closestPosition(to: CGPoint(x: lines[4].minX, y: lines[4].midY))
    )
    func mark(_ position: DocumentTextPosition, isUpstream: Bool) throws -> CGRect {
        let caret = try #require(layout.caretRect(at: position, isUpstream: isUpstream))
        return CGRect(x: caret.minX, y: caret.minY, width: 0, height: caret.height)
    }
    func area(_ top: Int, _ bottom: Int) -> CGRect {
        CGRect(x: 0, y: lines[top].midY, width: LayoutSample.width, height: 0)
            .union(CGRect(x: 0, y: lines[bottom].midY, width: LayoutSample.width, height: 0))
    }
    let below = layout.selectionRects(from: fifth, to: textEnd, in: area(0, 3))
    #expect(
        below.map(\.rect) == [
            try mark(fifth, isUpstream: false), try mark(textEnd, isUpstream: true),
        ]
    )
    let above = layout.selectionRects(from: textStart, to: fifth, in: area(4, 8))
    #expect(
        above.map(\.rect) == [
            try mark(textStart, isUpstream: false), try mark(fifth, isUpstream: true),
        ]
    )
}

@MainActor
@Test(
    "Each script in the corpus gets the same selection rectangles in an area as in the whole"
)
func areaSelectionMatchesWholeOverCorpus() async throws {
    for (name, text) in try LayoutSamples.corpus() {
        for width in [CGFloat(120), 150, 180] {
            let document = DocumentStorage(
                width: width,
                style: TextSize.largest.style
            )
            document.update(text: text, isComplete: true)
            await document.layout.waitForLayout()
            let layout = document.layout
            let start = try #require(layout.textStart)
            let end = try #require(layout.textEnd)
            let all = layout.selectionRects(from: start, to: end).map(\.rect)
            for top in stride(from: -400, to: layout.height, by: 37) {
                let area = CGRect(x: 0, y: top, width: width, height: 1_600)
                let shown = layout.selectionRects(from: start, to: end, in: area).map(\.rect)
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
    "A code block scrolled sideways keeps its selection inside its card and maps points to the code under them"
)
func scrolledCodeKeepsSelectionInsideItsCard() async throws {
    let line = String(repeating: "let total = rain.reduce(0, +) ", count: 4)
    let layout = await makeStorage("Intro.\n\n```swift\n\(line)\nlet b = 2\n```")
        .layout
    let bounds = CGRect(x: 0, y: 0, width: LayoutSample.width, height: layout.height)
    let block = try #require(layout.cards(in: bounds).first)
    let border = try #require(TextSize.standard.style.codeBlockBackground).borderWidth
    let card = block.frame.insetBy(dx: border, dy: 0)
    let scrollRange = block.content.upperBound - block.frame.width
    #expect(scrollRange > 0)
    let start = try #require(layout.textStart)
    let end = try #require(layout.textEnd)
    var positions: [DocumentTextPosition] = []
    for offset in [0, scrollRange / 2, scrollRange] {
        let rects = layout.selectionRects(from: start, to: end, scrolledBy: [block.id: offset])
            .map(\.rect)
            .filter { $0.minY >= block.frame.minY && $0.maxY <= block.frame.maxY }
        let firstLine = try #require(rects.first)
        for rect in rects {
            #expect(rect.minX >= card.minX && rect.maxX <= card.maxX)
        }
        let point = CGPoint(x: block.frame.midX, y: firstLine.midY)
        positions.append(
            try #require(layout.closestPosition(to: point, scrolledBy: [block.id: offset]))
        )
    }
    #expect(layout.distance(from: positions[0], to: positions[1]) > 0)
    #expect(layout.distance(from: positions[1], to: positions[2]) > 0)
}

@MainActor
@Test(
    "Moving up or down in a code block keeps a hidden column and stops at the block's lines"
)
func lineMovesKeepHiddenCodeColumn() async throws {
    let line = String(repeating: "abcdefghij", count: 10)
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.layout = await makeStorage("```\n\(line)\n\(line)\n```").layout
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
    "Moving up more lines than a wrapped paragraph has finds no position"
)
func lineMovesCountWrappedLines() async throws {
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.layout = await makeStorage("short " + String(repeating: "M", count: 22))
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
    "Moving by no lines keeps the position at a change of direction"
)
func zeroLineMoveKeepsPosition() async throws {
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.layout = await makeStorage("abc \u{05D0}\u{05D1}\u{05D2}\u{05D3} def")
        .layout
    let start = try #require(surface.position(from: surface.beginningOfDocument, offset: 8))
    let moved = try #require(surface.position(from: start, in: .down, offset: 0))
    #expect(surface.offset(from: start, to: moved) == 0)
}

@MainActor
@Test(
    "Moving up or down by a line from any place in a wrapped paragraph lands on the line beside it"
)
func lineMovesLandBesideTheirLine() async throws {
    for width in stride(from: CGFloat(100), through: 200, by: 10) {
        let document = DocumentStorage(
            width: width,
            style: TextSize.standard.style
        )
        document.update(text: "- one two three four five six seven", isComplete: true)
        await document.layout.waitForLayout()
        let surface = MarkdownSurfaceView(frame: .zero)
        surface.layout = document.layout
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
    let document = DocumentStorage(
        width: width,
        style: TextSize.standard.style
    )
    document.update(text: text, isComplete: true)
    await document.layout.waitForLayout()
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.layout = document.layout
    let fragment = try #require(document.layout.allFragments().first)
    try #require(fragment.layout.lines.count >= 2)
    try #require(fragment.layout.start(ofLine: 1) == 2)
    let start = surface.beginningOfDocument
    let position = try #require(surface.position(from: start, offset: offset))
    let below = try #require(surface.position(from: position, in: .down, offset: 1))
    #expect(surface.offset(from: start, to: below) == 3)
}

@MainActor
@Test("A caret at the end of a wrapped line stays there when a move goes nowhere")
func emptyMoveKeepsTheLineOfACaret() async throws {
    let document = DocumentStorage(width: 60, style: TextSize.standard.style)
    document.update(text: "one two three four five", isComplete: true)
    await document.layout.waitForLayout()
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.layout = document.layout
    let line = try #require(document.layout.allFragments().first?.layout.lines.first).bounds
    let end = try #require(surface.closestPosition(to: CGPoint(x: 59, y: line.midY)))
    let caret = surface.caretRect(for: end)
    try #require(caret.midY < line.maxY)
    let moved = [
        surface.position(from: end, offset: 0),
        surface.position(from: end, in: .right, offset: 0),
    ]
    for position in moved {
        #expect(surface.caretRect(for: try #require(position)) == caret)
    }
}

@MainActor
@Test("Moving up past a line that starts inside a character lands before that character")
func lineMoveUpPastALineInsideACharacterLandsBeforeIt() async throws {
    let document = DocumentStorage(
        width: 10,
        style: TextSize.standard.style
    )
    document.update(text: "a \u{0301}b", isComplete: true)
    await document.layout.waitForLayout()
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.layout = document.layout
    let fragment = try #require(document.layout.allFragments().first)
    try #require(fragment.layout.lines.count == 3)
    let start = surface.beginningOfDocument
    let position = try #require(surface.position(from: start, offset: 3))
    let above = try #require(surface.position(from: position, in: .up, offset: 1))
    #expect(surface.offset(from: start, to: above) == 1)
}

@MainActor
@Test("Extending from a line start inside a character takes the whole character")
func characterExtensionFromALineStartInsideACharacterTakesItWhole() async throws {
    let document = DocumentStorage(
        width: 60,
        style: TextSize.standard.style
    )
    document.update(text: "a \u{200D}bcdefghij", isComplete: true)
    await document.layout.waitForLayout()
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.layout = document.layout
    let fragment = try #require(document.layout.allFragments().first)
    try #require(fragment.layout.lines.count > 1)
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
    let document = DocumentStorage(width: 300, style: style)
    document.update(text: "\u{2028}", isComplete: true)
    await document.layout.waitForLayout()
    let surface = MarkdownSurfaceView(frame: .zero)
    surface.layout = document.layout
    let fragment = try #require(document.layout.allFragments().first)
    try #require(fragment.layout is CoreBlockLayout && fragment.layout.lines.count == 2)
    let start = surface.beginningOfDocument
    let end = surface.endOfDocument
    let above = try #require(surface.position(from: end, in: .up, offset: 1))
    #expect(surface.offset(from: start, to: above) == 0)
    #expect(surface.position(from: end, in: .down, offset: 1) == nil)
}
