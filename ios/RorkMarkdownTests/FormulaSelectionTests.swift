@_spi(Math) import RorkMarkdown
import Testing
import UIKit

/// Lays out a reply with every math delimiter on.
@MainActor
private func mathReply(
    _ text: String,
    width: CGFloat = LayoutSample.width,
    isComplete: Bool = true
) async -> ReplyDocument {
    let document = ReplyDocument(
        width: width,
        style: TextSize.standard.style,
        laysOutTextWithCore: true,
        mathDelimiters: .all
    )
    document.update(text: text, isComplete: isComplete)
    await document.layout.laidOut()
    return document
}

@MainActor
@Test(
    "Copied formulas are the TeX of the reply with its delimiters",
    arguments: [
        ("Let $x^2$ and \\(y\\) be.", nil),
        ("$$\nx = 1 \\\\\ny = 2\n$$", nil),
        ("$$x$$\n\n\\[\ny\n\\]", nil),
        ("```math\na\n```", nil),
        ("````math\n\\text{```}\n````", nil),
        ("~~~math\na\n~~~", "```math\na\n```"),
        ("> A \\(b\n> c\\) d\n>\n> $$\n> x\n> $$", "A \\(b\nc\\) d\n$$\nx\n$$"),
        ("- One $a$\n- Two $b$", "•\tOne $a$\n•\tTwo $b$"),
        ("$" + String(repeating: "{", count: 200) + String(repeating: "}", count: 200) + "$", nil),
    ] as [(String, String?)]
)
func copiedFormulasAreTheirSource(sample: (source: String, copy: String?)) async throws {
    let reply = await mathReply(sample.source).layout
    let start = try #require(reply.textStart)
    let end = try #require(reply.textEnd)
    let copy = reply.copiedText(from: start, to: end)
    #expect(copy == sample.copy ?? sample.source)
}

@MainActor
@Test(
    "An open formula copies all of its source and no closing delimiter",
    arguments: ["Let $$x + \\fra", "$$\nx + \\fra", "Let \\(x + \\fra", "```math\nx\n\\fra"]
)
func openFormulaCopiesItsSource(source: String) async throws {
    let reply = await mathReply(source, isComplete: false).layout
    let start = try #require(reply.textStart)
    let end = try #require(reply.textEnd)
    #expect(reply.copiedText(from: start, to: end) == source)
}

@MainActor
@Test("A selection that touches a formula takes in all of it")
func selectionTakesInWholeFormulas() async throws {
    let reply = await mathReply("Let $a + b$ be.\n\n$$x + y$$").layout
    let start = try #require(reply.textStart)
    let end = try #require(reply.textEnd)
    let inline = try #require(
        reply.characterAlignedRange(
            from: ReplyTextPosition(unit: start.unit, offset: 6),
            to: ReplyTextPosition(unit: start.unit, offset: 8)
        )
    )
    #expect(reply.copiedText(from: inline.start, to: inline.end) == "$a + b$")
    #expect(reply.position(inline.start, movedByCharacters: 1) == inline.end)
    #expect(reply.position(inline.end, movedByCharacters: -1) == inline.start)

    let display = try #require(
        reply.characterAlignedRange(
            from: ReplyTextPosition(unit: end.unit, offset: 1),
            to: ReplyTextPosition(unit: end.unit, offset: 2)
        )
    )
    #expect(reply.copiedText(from: display.start, to: display.end) == "$$x + y$$")
}

@MainActor
@Test("A double tap on either side of a formula finds the whole formula as a word")
func formulaIsOneWord() async throws {
    let document = await mathReply("Let $a + b$ be")
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
    )
    surface.reply = document.layout
    let words = surface.tokenizer
    let forward = UITextDirection.storage(.forward)
    let backward = UITextDirection.storage(.backward)
    let before = try #require(surface.position(from: surface.beginningOfDocument, offset: 4))
    let after = try #require(surface.position(from: before, offset: "\u{2066}a + b\u{2069}".count))
    let inside = try #require(surface.position(from: before, offset: 3))
    for (position, direction) in [(before, forward), (inside, forward), (after, backward)] {
        let word = try #require(
            words.rangeEnclosingPosition(position, with: .word, inDirection: direction)
        )
        #expect(surface.text(in: word) == "\u{2066}a + b\u{2069}")
        #expect(words.isPosition(position, withinTextUnit: .word, inDirection: direction))
    }
    let previous = words.rangeEnclosingPosition(before, with: .word, inDirection: backward)
    #expect(previous.flatMap(surface.text(in:)) != "\u{2066}a + b\u{2069}")
    #expect(words.isPosition(before, atBoundary: .word, inDirection: backward))
    #expect(words.isPosition(after, atBoundary: .word, inDirection: forward))
    #expect(!words.isPosition(inside, atBoundary: .word, inDirection: forward))
    let next = try #require(
        words.position(from: before, toBoundary: .word, inDirection: forward)
    )
    #expect(surface.compare(next, to: after) == .orderedSame)
}

@MainActor
@Test("A move by lines passes through a formula that wraps")
func linesPassThroughAWrappedFormula() async throws {
    let terms = (1...30).map { "x_{\($0)}" }.joined(separator: " + ")
    let reply = await mathReply("Let $\(terms)$ be the sum.\n\nEnd").layout
    let end = try #require(reply.textEnd)
    var position = try #require(reply.textStart)
    let lines = try #require(reply.resolve(position)?.unit.layout.lines.count)
    #expect(lines > 3)
    for _ in 0..<lines where position.unit != end.unit {
        position = try #require(reply.position(position, movedByLines: 1))
    }
    #expect(position.unit == end.unit)
    for _ in 0..<lines where position.offset != "Let ".count {
        position = try #require(reply.position(position, movedByLines: -1))
    }
    #expect(position.offset == "Let ".count)
}

@MainActor
@Test("VoiceOver reads each formula in words, in the language of the text around it")
func voiceOverReadsFormulasInWords() async {
    let document = await mathReply(
        """
        ## Roots of $x$

        If $a = 1$, then [see $b$](https://example.com).

        > $$c$$
        > holds here.

        - $x$ is real

        Пусть $a$ — положительное число.

        $$c$$
        """
    )
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
    )
    surface.reply = document.layout
    let elements = (surface.accessibilityElements ?? []).compactMap {
        $0 as? UIAccessibilityElement
    }
    #expect(
        elements.map(\.accessibilityLabel) == [
            "Roots of x",
            "If", "a equals 1", ", then see", "b",
            "see b",
            "c", "holds here.",
            "x", "is real",
            "Пусть", "а", "— положительное число.",
            "цэ",
        ]
    )
    #expect(
        elements.map(\.accessibilityLanguage) == [
            nil, nil, "en", nil, "en", nil, "en", nil, "en", nil, nil, "ru", nil, "ru",
        ]
    )
    #expect(elements.first?.accessibilityTraits == .header)
    #expect(elements.map(\.accessibilityFrameInContainerSpace).allSatisfy { !$0.isEmpty })
}
