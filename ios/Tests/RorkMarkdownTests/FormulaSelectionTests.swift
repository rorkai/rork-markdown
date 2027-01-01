import RorkMarkdown
import Testing
import UIKit

/// Lays out a document with every math delimiter on.
@MainActor
private func makeMathStorage(
    _ text: String,
    width: CGFloat = LayoutSample.width,
    isComplete: Bool = true
) async -> DocumentStorage {
    let document = DocumentStorage(
        width: width,
        style: TextSize.standard.style,
        mathDelimiters: .all
    )
    document.update(text: text, isComplete: isComplete)
    await document.layout.waitForLayout()
    return document
}

@MainActor
@Test(
    "Copied formulas are the TeX of the document with its delimiters",
    arguments: [
        ("Let $x^2$ and \\(y\\) be.", nil),
        ("$$\nx = 1 \\\\\ny = 2\n$$", nil),
        ("$$x$$\n\n\\[\ny\n\\]", nil),
        ("```math\na\n```", nil),
        ("```math\n\n  \na\n\nb\n\n```", nil),
        ("> ```math\n>\n> a\n> ```", "```math\n\na\n```"),
        ("````math\n\\text{```}\n````", nil),
        ("~~~math\na\n~~~", "```math\na\n```"),
        ("```math\na", "```math\na\n```"),
        ("> A \\(b\n> c\\) d\n>\n> $$\n> x\n> $$", "A \\(b\nc\\) d\n$$\nx\n$$"),
        ("- One $a$\n- Two $b$", "•\tOne $a$\n•\tTwo $b$"),
        ("- $$x^2$$\n- \\[\n  y\n  \\]", "•\t$$x^2$$\n•\t\\[\ny\n\\]"),
        ("| Norm |\n| --- |\n| $\\|x\\|$ |", "Norm\n$|x|$"),
        ("$" + String(repeating: "{", count: 200) + String(repeating: "}", count: 200) + "$", nil),
    ] as [(String, String?)]
)
func copiedFormulasAreTheirSource(sample: (source: String, copy: String?)) async throws {
    let layout = await makeMathStorage(sample.source).layout
    let start = try #require(layout.textStart)
    let end = try #require(layout.textEnd)
    let copy = layout.copy(from: start, to: end).plainText
    #expect(copy == sample.copy ?? sample.source)
}

@MainActor
@Test(
    "An open formula copies all of its source and no closing delimiter",
    arguments: [
        ("$$\nx + \\fra", nil),
        ("Let \\(x + \\fra", nil),
        ("Let \\(x\n\\fra", nil),
        ("```math\nx\n\\fra", nil),
        ("```math\nx \\fra", nil),
        ("> $$\n> x\n> \\fra", "$$\nx\n\\fra"),
    ] as [(String, String?)]
)
func openFormulaCopiesItsSource(sample: (source: String, copy: String?)) async throws {
    let layout = await makeMathStorage(sample.source, isComplete: false).layout
    let start = try #require(layout.textStart)
    let end = try #require(layout.textEnd)
    #expect(layout.copy(from: start, to: end).plainText == sample.copy ?? sample.source)
}

@MainActor
@Test("A selection that touches a formula takes in all of it")
func selectionTakesInWholeFormulas() async throws {
    let layout = await makeMathStorage("Let $a + b$ be.\n\n$$x + y$$").layout
    let start = try #require(layout.textStart)
    let end = try #require(layout.textEnd)
    let inline = try #require(
        layout.characterAlignedRange(
            from: DocumentTextPosition(fragment: start.fragment, offset: 6),
            to: DocumentTextPosition(fragment: start.fragment, offset: 8)
        )
    )
    #expect(layout.copy(from: inline.start, to: inline.end).plainText == "$a + b$")
    #expect(layout.position(inline.start, movedByCharacters: 1) == inline.end)
    #expect(layout.position(inline.end, movedByCharacters: -1) == inline.start)

    let display = try #require(
        layout.characterAlignedRange(
            from: DocumentTextPosition(fragment: end.fragment, offset: 1),
            to: DocumentTextPosition(fragment: end.fragment, offset: 2)
        )
    )
    #expect(layout.copy(from: display.start, to: display.end).plainText == "$$x + y$$")
}

@MainActor
@Test("A double tap on either side of a formula finds the whole formula as a word")
func formulaIsOneWord() async throws {
    let document = await makeMathStorage("Let $a + b$ be")
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
    )
    surface.layout = document.layout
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
    func moves(_ direction: UITextDirection) throws -> [Int] {
        var offsets: [Int] = []
        var position = direction == backward ? surface.endOfDocument : surface.beginningOfDocument
        while let next = words.position(from: position, toBoundary: .word, inDirection: direction) {
            position = next
            offsets.append(surface.offset(from: surface.beginningOfDocument, to: position))
        }
        return offsets
    }
    #expect(try moves(forward) == [3, 4, 11, 12, 14])
    #expect(try moves(.layout(.right)) == [3, 4, 11, 12, 14])
    #expect(try moves(backward) == [12, 11, 4, 3, 0])
}

@MainActor
@Test("Punctuation around a formula is not part of the formula's word")
func punctuationIsNotPartOfAFormulasWord() async throws {
    let document = await makeMathStorage("Use ($+$) here")
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
    )
    surface.layout = document.layout
    let words = surface.tokenizer
    func position(_ offset: Int) throws -> UITextPosition {
        try #require(surface.position(from: surface.beginningOfDocument, offset: offset))
    }
    func offset(_ position: UITextPosition?) throws -> Int {
        surface.offset(from: surface.beginningOfDocument, to: try #require(position))
    }
    for isForward in [true, false] {
        let direction = UITextDirection.storage(isForward ? .forward : .backward)
        let stops = isForward ? [4, 5, 8, 9] : [9, 8, 5, 4]
        for (start, end) in zip(stops, stops.dropFirst()) {
            let place = try position(start)
            let move = words.position(from: place, toBoundary: .word, inDirection: direction)
            #expect(try offset(move) == end)
            let word = try #require(
                words.rangeEnclosingPosition(place, with: .word, inDirection: direction)
            )
            #expect(try offset(word.start) == min(start, end))
            #expect(try offset(word.end) == max(start, end))
        }
    }
}

@MainActor
@Test("An open formula that ends with a line break takes no line after it")
func openFormulaEndsOnItsLine() async throws {
    let layouts = [
        await makeMathStorage("Let \\(x + y\n\\fra", isComplete: false),
        await makeMathStorage("Let \\(x + y", isComplete: false),
    ].map(\.layout)
    #expect(layouts.map { $0.allFragments().first?.layout.lines.count } == [1, 1])
    let text = layouts[0].text(of: try #require(layouts[0].allFragments().first))
    let layout = text.layout
    let formula = try #require(layout.formulas.first?.range)
    let frame = try #require(layout.selectionRects(in: formula).first?.rect)
    for place in [0.2, 0.8] {
        let point = CGPoint(x: frame.minX + place * frame.width, y: frame.midY)
        #expect(text.characterRange(at: point) == formula)
    }
}

@MainActor
@Test("A move by words stops at the edge of a formula in any paragraph")
func wordMovesStopAtFormulas() async throws {
    let samples = [
        ("Let\n\n$x$\n\nbe", 3, UITextDirection.storage(.forward), 4),
        ("Let\n\n$x$\n\nbe", 8, .storage(.backward), 7),
        ("Sign:$+$", 4, .storage(.forward), 5), ("$+$-sign", 4, .storage(.backward), 3),
        ("Let\n\n$+$-sign", 3, .storage(.forward), 4),
        ("Sign:$+$\n\nEnd", 9, .storage(.backward), 8),
    ]
    for (text, offset, direction, stop) in samples {
        let document = await makeMathStorage(text)
        let surface = MarkdownSurfaceView(
            frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
        )
        surface.layout = document.layout
        let start = surface.beginningOfDocument
        let position = try #require(surface.position(from: start, offset: offset))
        let boundary = try #require(
            surface.tokenizer.position(from: position, toBoundary: .word, inDirection: direction)
        )
        #expect(surface.offset(from: start, to: boundary) == stop)
    }
}

@MainActor
@Test("A tap finds the nearer end of a formula, also of one that shows its source")
func tapFindsTheNearerEndOfAFormula() async throws {
    let samples = [
        ("> $$x + y + z$$\n> next", false, 0.3), ("> \\(x+👍🏽\\)\n> next", true, 0.3),
        ("Let \\(x+👍🏽\\)שלום", true, 0.3), ("שלום \\(abc👍🏽abc\\) סוף", true, 0.7),
    ]
    for (sample, showsSource, start) in samples {
        let document = await makeMathStorage(sample).layout
        let text = document.text(of: try #require(document.allFragments().first))
        let layout = text.layout
        #expect(layout.formulas.first?.showsSource == showsSource)
        let formula = try #require(layout.formulas.first?.range)
        let frame = layout.selectionRects(in: formula).reduce(CGRect.null) { $0.union($1.rect) }
        for (place, end) in [(start, formula.lowerBound), (1 - start, formula.upperBound)] {
            let point = CGPoint(x: frame.minX + place * frame.width, y: frame.midY)
            #expect(text.offset(closestTo: point) == end)
            #expect(text.characterRange(at: point) == formula)
        }
        let carets = [formula.lowerBound, formula.upperBound].map { text.caretRect(at: $0).minX }
        #expect((carets[0] < frame.midX) == (start < 0.5))
        #expect((carets[1] > frame.midX) == (start < 0.5))
    }
}

@MainActor
@Test("A move by lines passes through a formula that wraps")
func linesPassThroughAWrappedFormula() async throws {
    let terms = (1...30).map { "x_{\($0)}" }.joined(separator: " + ")
    let layout = await makeMathStorage("Let $\(terms)$ be the sum.\n\nEnd").layout
    let end = try #require(layout.textEnd)
    var position = try #require(layout.textStart)
    let lines = try #require(layout.resolve(position)?.fragment.layout.lines.count)
    #expect(lines > 3)
    for _ in 0..<lines where position.fragment != end.fragment {
        position = try #require(layout.caret(DocumentCaret(position), movedByLines: 1)?.position)
    }
    #expect(position.fragment == end.fragment)
    for _ in 0..<lines where position.offset != "Let ".count {
        position = try #require(layout.caret(DocumentCaret(position), movedByLines: -1)?.position)
    }
    #expect(position.offset == "Let ".count)
}

@MainActor
@Test("VoiceOver reads each formula in words, in the language of the text around it")
func voiceOverReadsFormulasInWords() async {
    let document = await makeMathStorage(
        """
        ## Roots of a\\(x\\)b

        If $a = 1$, then [see $b$](https://example.com).

        > $$c$$
        > holds here.

        - $x$ is real
        - $$y$$

        Пусть $a$ — положительное число.

        $$c$$
        """
    )
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
    )
    surface.layout = document.layout
    let elements = (surface.accessibilityElements ?? []).compactMap {
        $0 as? UIAccessibilityElement
    }
    #expect(
        elements.map(\.accessibilityLabel) == [
            "Roots of a x b",
            "If", "a equals 1", ", then see", "b",
            "see b",
            "c", "holds here.",
            "x", "is real",
            "y",
            "Пусть", "а", "— положительное число.",
            "цэ",
        ]
    )
    #expect(
        elements.map(\.accessibilityLanguage) == [
            nil, nil, "en", nil, "en", nil, "en", nil, "en", nil, "en", nil, "ru", nil, "ru",
        ]
    )
    #expect(elements.first?.accessibilityTraits == .header)
    #expect(elements.map(\.accessibilityFrameInContainerSpace).allSatisfy { !$0.isEmpty })
}

@MainActor
@Test("A heading with a formula inside a quote or a list item is one heading")
func nestedHeadingIsOneElement() async {
    let document = await makeMathStorage(
        "> Above $a$\n>\n> ## Roots of $x$ and $y$\n>\n> Let $b$ be.\n\n- # Step $n$"
    )
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
    )
    surface.layout = document.layout
    let elements = (surface.accessibilityElements ?? []).compactMap {
        $0 as? UIAccessibilityElement
    }
    let headings = elements.filter { $0.accessibilityTraits == .header }
    #expect(headings.map(\.accessibilityLabel) == ["Roots of x and y", "•\tStep n"])
    #expect(
        elements.map(\.accessibilityLabel) == [
            "Above", "a", "Roots of x and y", "Let", "b", "be.", "•\tStep n",
        ]
    )
}

@MainActor
@Test("The words of a table tell the language of a formula near it, and code does not")
func tableWordsTellTheLanguageOfAFormula() async {
    let samples = [
        ("| Величина |\n|---|\n| Длина и ширина комнаты |", "ru"),
        ("| Длина комнаты |\n|---|\n| Ширина комнаты |\n| Энергия |", "ru"),
        ("Вот величины, которые понадобятся.\n\n| Величина |\n|---|\n| Энергия |", "ru"),
        ("```\nДлина и ширина комнаты\n```", "en"),
    ]
    for (block, language) in samples {
        let document = await makeMathStorage("\(block)\n\n$$c$$")
        let surface = MarkdownSurfaceView(
            frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
        )
        surface.layout = document.layout
        let formula = surface.accessibilityElements?.last as? UIAccessibilityElement
        #expect(formula?.accessibilityLanguage == language)
    }
}
