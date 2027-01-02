import CoreGraphics
import CoreText
import Foundation
import Testing
import UIKit

@testable import RorkMarkdown

@MainActor
private func makeLayout(_ text: String) async -> DocumentLayout {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style
    )
    document.update(text: text, isComplete: true)
    await document.layout.waitForLayout()
    return document.layout
}

@MainActor
private func allFragments(of documentLayout: DocumentLayout) -> [PlacedFragment] {
    documentLayout.fragments(
        in: CGRect(x: 0, y: -1, width: LayoutSample.width, height: documentLayout.height + 2)
    )
}

@MainActor
@Test(
    "The core lays out paragraphs, headings, quotes, list items, code blocks and HTML"
)
func coreLaysOutTheElementsItCan() async throws {
    let documentLayout = await makeLayout(
        """
        # Heading

        Some **bold**, *italics*, `code` and a [link](https://example.com).

        > A quote

        - An item
        - [ ] A task

        Some ~~struck~~ and <u>underlined</u> text.

        ภาษาไทยไม่มีช่องว่าง

        | A | B |
        | - | - |
        | 1 | 2 |

        ```
        code
        ```

        <div>html</div>
        """
    )
    let fragments = allFragments(of: documentLayout)
    #expect(fragments.count == 11)
    #expect(
        fragments.filter { $0.layout is CoreBlockLayout }.map(\.layout.text) == [
            "Heading", "Some bold, italics, code and a link.", "A quote", "•\tAn item",
            "\tA task", "Some struck and <u>underlined</u> text.", "ภาษาไทยไม่มีช่องว่าง",
            "code", "<div>html</div>",
        ]
    )
}

@MainActor
@Test("The ink of fragments that the core lays out stays apart across list items and blocks")
func coreFragmentsKeepTheirInkApart() async throws {
    let below = String(repeating: "\u{0316}", count: 12)
    let above = String(repeating: "\u{0301}", count: 12)
    let items = ["g" + below, "A" + above, "plain"]
    let list = items.map { "- " + $0 }.joined(separator: "\n")
    let documentLayout = await makeLayout(list + "\n\ng\(below)\n\nA\(above)\n")
    let fragments = allFragments(of: documentLayout)
    try #require(fragments.count == 5)
    #expect(fragments.allSatisfy { $0.layout is CoreBlockLayout })
    for (upper, lower) in zip(fragments, fragments.dropFirst()) {
        let upperInk = try #require(upper.layout.verticalInkExtent)
        let lowerInk = try #require(lower.layout.verticalInkExtent)
        #expect(
            lower.top + lowerInk.lowerBound
                >= upper.top + upperInk.upperBound - CoreBlockLayout.inkTolerance,
            "The ink of \(lower.layout.text.debugDescription) reaches into the ink above it."
        )
    }
    let quote = TestDocument(markdown: items.map { "> - " + $0 }.joined(separator: "\n"))
    var style = TextSize.standard.style
    style.quoteIndent = 0
    style.quoteRuleWidth = 0
    let whole = try CoreBlockLayout.layout(
        of: quote,
        style: style,
        width: LayoutSample.width,
        fonts: CoreFontState()
    )
    let baselines = fragments.prefix(3).flatMap { fragment in
        fragment.layout.lines.map { fragment.top - fragments[0].top + $0.baseline }
    }
    #expect(baselines == whole.lines.map(\.baseline))
}

@MainActor
@Test(
    "A link in text of both directions is found where its text is drawn"
)
func linkInMixedTextIsFoundUnderItsText() async throws {
    let documentLayout = await makeLayout(
        """
        Read שלום [the guide](https://example.com) עולם now.

        שלום [the guide](https://example.com) עולם ועוד מילים.
        """
    )
    let fragments = allFragments(of: documentLayout)
    try #require(fragments.count == 2)
    for fragment in fragments {
        let text = fragment.layout.text as NSString
        let link = text.range(of: "the guide")
        let other = text.range(of: "עולם")
        let rects = fragment.layout.frames(of: [link, other].map { $0.location..<NSMaxRange($0) })
        let (linkRects, otherRects) = (rects[0], rects[1])
        #expect(!linkRects.isEmpty && !otherRects.isEmpty)
        for rect in linkRects {
            let point = CGPoint(x: rect.midX, y: fragment.top + rect.midY)
            #expect(documentLayout.link(at: point)?.destination == "https://example.com")
        }
        for rect in otherRects {
            #expect(
                documentLayout.link(at: CGPoint(x: rect.midX, y: fragment.top + rect.midY)) == nil
            )
        }
    }
}

/// Returns the heights of a fragment's ink in points from the top of the document.
@MainActor
private func ink(of fragment: PlacedFragment) throws -> ClosedRange<CGFloat> {
    let ink = try #require(fragment.layout.verticalInkExtent)
    return (fragment.top + ink.lowerBound)...(fragment.top + ink.upperBound)
}

@MainActor
@Test("The ink of the first and the last fragment that the core lays out stays inside the document")
func coreInkStaysInsideTheDocument() async throws {
    let documentLayout = await makeLayout(
        "A\(String(repeating: "\u{0301}", count: 12)) rises.\n\nPlain words.\n\n"
            + "g\(String(repeating: "\u{0316}", count: 12)) sinks."
    )
    let fragments = allFragments(of: documentLayout)
    try #require(fragments.count == 3)
    #expect(try ink(of: fragments[0]).lowerBound >= -CoreBlockLayout.inkTolerance)
    #expect(
        try ink(of: fragments[2]).upperBound <= documentLayout.height + CoreBlockLayout.inkTolerance
    )
}

@MainActor
@Test(
    "The ink of fragments that the core lays out stays clear of code cards and of the fragments past an empty heading"
)
func coreInkStaysClearOfCardsAndEmptyFragments() async throws {
    let below = "g\(String(repeating: "\u{0316}", count: 12)) sinks."
    let above = "A\(String(repeating: "\u{0301}", count: 8)) rises."
    let headed = await makeLayout("\(below)\n\n#\n\n\(above)")
    let fragments = allFragments(of: headed)
    try #require(fragments.count == 3)
    #expect(try ink(of: fragments[2]).lowerBound >= ink(of: fragments[0]).upperBound)
    let carded = await makeLayout("\(below)\n\n```\nlet x = 1\n```\n\n\(above)")
    let card = try #require(
        carded.cards(in: CGRect(x: 0, y: 0, width: LayoutSample.width, height: carded.height))
            .first
    ).frame
    let text = allFragments(of: carded)
    try #require(text.count == 3)
    #expect(try ink(of: text[0]).upperBound <= card.minY + CoreBlockLayout.inkTolerance)
    #expect(try ink(of: text[2]).lowerBound >= card.maxY - CoreBlockLayout.inkTolerance)
}

@MainActor
@Test("The ink of plain text moves no fragment down")
func plainTextKeepsItsHeights() async throws {
    let text = """
        # A heading

        A paragraph with **bold** words and a [link](https://example.com).

        A paragraph with ~~struck~~ words.

        - One item
        - Another item

        > A quote

        ```
        let x = 1
        ```

        The end.
        """
    let tops: [CGFloat] = [0, 42, 72, 102, 124, 154, 232, 272]
    let fragments = allFragments(of: await makeLayout(text))
    try #require(fragments.count == tops.count)
    for (fragment, top) in zip(fragments, tops) {
        #expect(
            abs(fragment.top - top) <= 0.01,
            "\(fragment.layout.text.debugDescription) lies at \(fragment.top), not at \(top)"
        )
    }
}

@MainActor
@Test(
    "A link is found under the marks that rise above its line"
)
func linkIsFoundUnderItsMarks() async throws {
    let marks = String(repeating: "\u{0301}", count: 8)
    let documentLayout = await makeLayout(
        "Read this.\n\n[A\(marks)](https://example.com) now."
    )
    let fragments = allFragments(of: documentLayout)
    try #require(fragments.count == 2)
    let letter = try #require(fragments[1].layout.selectionRects(in: 0..<9).first).rect
    let top = try ink(of: fragments[1]).lowerBound
    let point = CGPoint(x: letter.midX, y: top + 3)
    #expect(documentLayout.link(at: point)?.destination == "https://example.com")
}

@MainActor
@Test(
    "A point on marks that rise into the line above opens their link, across blocks and between the lines of a paragraph"
)
func linkUnderRisingMarksWinsOverTheLinkAbove() async throws {
    let lower = "[A\(String(repeating: "\u{0301}", count: 8))](https://example.com/lower)"
    for text in [
        "[Word](https://example.com/upper)\n\n\(lower)",
        "[Word](https://example.com/upper)\\\n\(lower)",
        "[Word](https://example.com/upper)\u{2028}\u{2028}\(lower)",
    ] {
        let documentLayout = await makeLayout(text)
        let fragments = allFragments(of: documentLayout)
        let found = fragments.lazy.compactMap { fragment in
            fragment.layout.links.first { $0.destination.hasSuffix("lower") }.map { (fragment, $0) }
        }
        let (fragment, link) = try #require(found.first)
        let frame = try #require(link.frames.first).offsetBy(dx: 0, dy: fragment.top)
        let upperBox = fragments[0].top + fragments[0].layout.lines[0].bounds.maxY
        try #require(frame.minY < upperBox, "\(text.debugDescription)")
        let point = CGPoint(x: frame.midX, y: (frame.minY + upperBox) / 2)
        #expect(
            documentLayout.link(at: point)?.destination == "https://example.com/lower",
            "\(text.debugDescription)"
        )
    }
}

@MainActor
@Test(
    "A point on marks that rise into the paragraph above finds a character of their own paragraph"
)
func characterUnderRisingMarksIsInTheirParagraph() async throws {
    let documentLayout = await makeLayout(
        "Word.\n\nA\(String(repeating: "\u{0301}", count: 24)) rises."
    )
    let fragments = allFragments(of: documentLayout)
    try #require(fragments.count == 2)
    let letter = try #require(fragments[1].layout.selectionRects(in: 0..<25).first).rect
    let upperBox = fragments[0].top + fragments[0].layout.height
    let top = try ink(of: fragments[1]).lowerBound
    try #require(top < upperBox)
    let point = CGPoint(x: letter.midX, y: (top + upperBox) / 2)
    #expect(try #require(documentLayout.character(at: point)).start.fragment == fragments[1].id)
}

@MainActor
@Test(
    "A document keeps room for the ink of a fragment that the core lays out while a block below it waits"
)
func documentKeepsRoomForInkWhileABlockWaits() async throws {
    let jobs = HeldJobs()
    jobs.isHolding = false
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let sinks = "g\(String(repeating: "\u{0316}", count: 24)) sinks."
    document.update(text: sinks, isComplete: false)
    await document.layout.waitForLayout()
    let fragment = try #require(document.layout.allFragments().first)
    try #require(fragment.layout is CoreBlockLayout)
    let bottom = try ink(of: fragment).upperBound
    #expect(document.layout.height >= bottom - CoreBlockLayout.inkTolerance)
    jobs.isHolding = true
    document.update(text: sinks + "\n\nNext", isComplete: false)
    #expect(document.layout.height >= bottom - CoreBlockLayout.inkTolerance)
}

@MainActor
@Test(
    "A heading's background keeps its padding around the ink of its text, and the ink of the text around it out"
)
func headingBackgroundHoldsItsInk() async throws {
    var style = TextSize.standard.style
    style.headingPadding = style.headingPadding.map { _ in BlockPadding(top: 6, bottom: 6) }
    style.headingBackgrounds = style.headingPadding.map { _ in
        BlockBackground(color: .systemRed, cornerRadius: 0)
    }
    let document = DocumentStorage(width: LayoutSample.width, style: style)
    let below = String(repeating: "\u{0316}", count: 12)
    let above = String(repeating: "\u{0301}", count: 12)
    document.update(
        text: "g\(below) sinks.\n\n# A\(above) g\(below)\n\nA\(above) rises.\n\n# Plain",
        isComplete: true
    )
    await document.layout.waitForLayout()
    let documentLayout = document.layout
    let fragments = allFragments(of: documentLayout)
    try #require(fragments.count == 4)
    #expect(fragments.allSatisfy { $0.layout is CoreBlockLayout })
    let backgrounds = documentLayout.backgrounds(
        in: CGRect(x: 0, y: 0, width: LayoutSample.width, height: documentLayout.height)
    ).map(\.frame)
    try #require(backgrounds.count == 2)
    let tolerance = CoreBlockLayout.inkTolerance
    let headingInk = try ink(of: fragments[1])
    #expect(headingInk.lowerBound >= backgrounds[0].minY + 6 - tolerance)
    #expect(headingInk.upperBound <= backgrounds[0].maxY - 6 + tolerance)
    #expect(try ink(of: fragments[0]).upperBound <= backgrounds[0].minY + tolerance)
    #expect(try ink(of: fragments[2]).lowerBound >= backgrounds[0].maxY - tolerance)
    #expect(backgrounds[1].height == fragments[3].layout.height + 12)
}

/// Returns the frame of the card of a document's code block, and the fragments on it.
@MainActor
private func codeCard(
    of code: [String],
    indent: String
) async throws -> (frame: CGRect, fragments: [PlacedFragment]) {
    let lines = (["```"] + code + ["```"]).map { indent + $0 }.joined(separator: "\n")
    let documentLayout = await makeLayout((indent.isEmpty ? "" : "- Item\n\n") + lines)
    let cards = documentLayout.cards(
        in: CGRect(x: 0, y: 0, width: LayoutSample.width, height: documentLayout.height)
    )
    try #require(cards.count == 1)
    return (cards[0].frame, allFragments(of: documentLayout).filter { $0.card != nil })
}

@MainActor
@Test(
    "The card of a code block keeps its padding around accents that rise above its first line and sink below its last",
    arguments: ["", "  "]
)
func codeCardHoldsItsInk(indent: String) async throws {
    let above = "A\(String(repeating: "\u{0301}", count: 12))"
    let below = "g\(String(repeating: "\u{0316}", count: 12))"
    let plain = try await codeCard(of: ["let x = 1", "let y = 2"], indent: indent)
    let marked = try await codeCard(of: [above, below], indent: indent)
    let fragment = try #require(marked.fragments.first)
    try #require(fragment.layout is CoreBlockLayout)
    let markedInk = try ink(of: fragment)
    let padding = TextSize.standard.style.codeBlockPadding
    let tolerance = CoreBlockLayout.inkTolerance
    #expect(markedInk.lowerBound < fragment.top)
    #expect(markedInk.upperBound > fragment.top + fragment.layout.height)
    #expect(markedInk.lowerBound >= marked.frame.minY + padding.top - tolerance)
    #expect(markedInk.upperBound <= marked.frame.maxY - padding.bottom + tolerance)
    let plainFragment = try #require(plain.fragments.first)
    #expect(plainFragment.top - plain.frame.minY == padding.top)
    #expect(plain.frame.maxY - plainFragment.top - plainFragment.layout.height == padding.bottom)
}

@MainActor
@Test(
    "Vertical box characters leave a card as tall as letters do, also across the parts of a long block",
    arguments: ["", "  "]
)
func boxCharactersKeepTheHeightOfACard(indent: String) async throws {
    let count = 40
    let boxes = try await codeCard(of: Array(repeating: "\u{2502}", count: count), indent: indent)
    let letters = try await codeCard(of: Array(repeating: "a", count: count), indent: indent)
    try #require(boxes.fragments.count == 2)
    try #require(boxes.fragments.allSatisfy { $0.layout is CoreBlockLayout })
    let upper = try ink(of: boxes.fragments[0])
    let lower = try ink(of: boxes.fragments[1])
    try #require(upper.upperBound > lower.lowerBound + CoreBlockLayout.inkTolerance)
    #expect(boxes.frame.height == letters.frame.height)
}

@MainActor
@Test("Vertical box characters leave HTML as tall as letters do, also across the parts of a block")
func boxCharactersKeepTheHeightOfHTML() async throws {
    var style = TextSize.standard.style
    style.body = style.code
    var heights: [CGFloat] = []
    for character in ["a", "\u{2502}"] {
        let document = DocumentStorage(
            width: LayoutSample.width,
            style: style
        )
        let lines = ["<pre>"] + Array(repeating: character, count: 40) + ["</pre>"]
        document.update(text: lines.joined(separator: "\n"), isComplete: true)
        await document.layout.waitForLayout()
        try #require(allFragments(of: document.layout).count == 2)
        heights.append(document.layout.height)
    }
    #expect(heights[0] == heights[1])
}

@MainActor
@Test(
    "A document and a background without padding hold every pixel of the text",
    arguments: [2, 3]
)
func documentHoldsItsPixels(scale: CGFloat) async throws {
    let plain = TextSize.standard.style
    var framed = plain
    framed.headingPadding = plain.headingPadding.map { _ in .zero }
    framed.headingBackgrounds = plain.headingPadding.map { _ in
        BlockBackground(color: .systemRed, cornerRadius: 0)
    }
    for style in [plain, framed] {
        let document = DocumentStorage(
            width: LayoutSample.width,
            style: style
        )
        document.update(text: "# سلام", isComplete: true)
        await document.layout.waitForLayout()
        let documentLayout = document.layout
        let bounds = CGRect(x: 0, y: 0, width: LayoutSample.width, height: documentLayout.height)
        let fragment = try #require(allFragments(of: documentLayout).first)
        let layout = try #require(fragment.layout as? CoreBlockLayout)
        let canvas = InkCanvas(width: bounds.width, height: documentLayout.height, scale: scale) {
            context in
            context.translateBy(x: 0, y: fragment.top)
            layout.draw(lines: 0..<layout.lines.count, in: context, for: TextSize.standard.traits)
        }
        let ink = try #require(canvas.inkBounds)
        #expect(ink.maxY <= documentLayout.height)
        for background in documentLayout.backgrounds(in: bounds) {
            #expect(background.frame.minY <= ink.minY)
            #expect(background.frame.maxY >= ink.maxY)
        }
    }
}

@MainActor
@Test(
    "A point on marks that rise into a linked line above opens no link when their own text has none"
)
func unlinkedMarksOpenNoLinkAbove() async throws {
    let documentLayout = await makeLayout(
        "[Word](https://example.com)\n\nA\(String(repeating: "\u{0301}", count: 8)) rises."
    )
    let fragments = allFragments(of: documentLayout)
    try #require(fragments.count == 2)
    let letter = try #require(fragments[1].layout.selectionRects(in: 0..<9).first).rect
    let upperBox = fragments[0].top + fragments[0].layout.height
    let top = try ink(of: fragments[1]).lowerBound
    try #require(top < upperBox)
    #expect(documentLayout.link(at: CGPoint(x: letter.midX, y: (top + upperBox) / 2)) == nil)
}

@MainActor
@Test("A point on marks that rise into the line above finds a character of their own line")
func characterUnderRisingMarksIsOnTheirLine() async throws {
    let marked = "A\(String(repeating: "\u{0301}", count: 24))"
    let documentLayout = await makeLayout(
        "Word.\\\n[\(marked)](https://example.com) rises."
    )
    let fragments = allFragments(of: documentLayout)
    try #require(fragments.count == 1)
    let layout = fragments[0].layout
    try #require(layout.lines.count == 2)
    let link = try #require(layout.links.first?.frames.first)
    let upperBox = layout.lines[0].bounds.maxY
    try #require(link.minY < upperBox)
    let point = CGPoint(x: link.midX, y: fragments[0].top + (link.minY + upperBox) / 2)
    let character = try #require(documentLayout.character(at: point))
    #expect(character.start.offset == 6)
}

@MainActor
@Test("The ink of the core's text stays out of the code-span backgrounds of the fragment below")
func coreInkStaysOutOfBackgroundsBelow() async throws {
    let documentLayout = await makeLayout(
        "g\(String(repeating: "\u{0316}", count: 12)) sinks.\n\nA `word` here."
    )
    let fragments = allFragments(of: documentLayout)
    try #require(fragments.count == 2)
    let background = try #require(
        fragments[1].layout.rectangles(lines: fragments[1].layout.lines.indices, scale: 2)
            .first { $0.kind == .background }
    ).frame
    let inkBottom = try ink(of: fragments[0]).upperBound
    #expect(fragments[1].top + background.minY >= inkBottom - CoreBlockLayout.inkTolerance)
}

@MainActor
@Test("The ink of the core's text stays clear of a block above that waits for its layout")
func coreInkStaysClearOfABlockThatWaits() async throws {
    let jobs = HeldJobs()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let destination = "https://example.com/" + String(repeating: "a", count: 2_100)
    document.update(
        text: "Start\n\n[A link](\(destination))\n\nA\(String(repeating: "\u{0301}", count: 24))",
        isComplete: true
    )
    document.layout.ensureLayout(in: 0..<800)
    let fragments = document.layout.allFragments()
    try #require(fragments.count == 2)
    #expect(try ink(of: fragments[1]).lowerBound >= ink(of: fragments[0]).upperBound)
}

@MainActor
@Test("A list item whose ink rises into an area keeps its link when the items above it lay out")
func listItemWithRisingInkStaysWhenTheItemsAboveLayOut() throws {
    let jobs = HeldJobs()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    document.update(
        text: (1...10).map { "- Item \($0)\n" }.joined() + "- [Last](https://example.com) A"
            + String(repeating: "\u{0301}", count: 160),
        isComplete: true
    )
    let documentLayout = document.layout
    documentLayout.ensureLayout(in: (documentLayout.height - 1)..<documentLayout.height)
    let last = try #require(documentLayout.allFragments().last)
    try #require(last.layout is CoreBlockLayout && jobs.isHoldingAJob)
    try #require(try ink(of: last).lowerBound < last.top - 100)
    let x = try #require(last.layout.links.first?.frames.first).midX
    try #require(documentLayout.link(at: CGPoint(x: x, y: last.top - 50)) != nil)
    documentLayout.ensureLayout(in: (last.top - 80)..<(last.top - 20))
    let kept = try #require(documentLayout.allFragments().last)
    #expect(kept.layout.links.first?.destination == "https://example.com")
    #expect(
        documentLayout.link(at: CGPoint(x: x, y: kept.top - 50))?.destination
            == "https://example.com"
    )
}

@MainActor
@Test("A list item whose ink rises into an area stays below an item too long to lay out at once")
func listItemWithRisingInkStaysBelowALongItem() throws {
    let jobs = HeldJobs()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let long = "- [Long](https://example.com/\(String(repeating: "a", count: 2_100)))\n"
    document.update(
        text: (1...9).map { "- Item \($0)\n" }.joined() + long + "- [Last](https://example.com) A"
            + String(repeating: "\u{0301}", count: 160),
        isComplete: true
    )
    let documentLayout = document.layout
    documentLayout.ensureLayout(in: (documentLayout.height - 1)..<documentLayout.height)
    let last = try #require(documentLayout.allFragments().last)
    try #require(last.layout is CoreBlockLayout && jobs.isHoldingAJob)
    try #require(try ink(of: last).lowerBound < last.top - 100)
    let x = try #require(last.layout.links.first?.frames.first).midX
    documentLayout.ensureLayout(in: 0..<(last.top - 20))
    let kept = try #require(documentLayout.allFragments().last)
    #expect(kept.layout.links.first?.destination == "https://example.com")
    #expect(
        documentLayout.link(at: CGPoint(x: x, y: kept.top - 50))?.destination
            == "https://example.com"
    )
}

@MainActor
@Test("Ink that rises into view below a block that waits stays in place when the block lays out")
func risingInkInViewBelowABlockThatWaitsStaysInPlace() async throws {
    let jobs = HeldJobs()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    document.update(
        text: String(repeating: "ii ", count: 2_000) + "\n\nA"
            + String(repeating: "\u{0301}", count: 120),
        isComplete: true
    )
    let documentLayout = document.layout
    documentLayout.ensureLayout(in: (documentLayout.height - 1)..<documentLayout.height)
    let fragment = try #require(documentLayout.allFragments().first)
    try #require(fragment.layout is CoreBlockLayout && jobs.isHoldingAJob)
    let top = try ink(of: fragment).lowerBound
    try #require(top < fragment.top - 100)
    documentLayout.anchor = top - 50
    documentLayout.visibleHeight = 100
    var shifts: [CGFloat] = []
    documentLayout.onChange = { shifts.append($0) }
    jobs.isHolding = false
    jobs.startNext()
    await documentLayout.waitForLayout()
    let moved = try #require(documentLayout.allFragments().last)
    try #require(moved.top != fragment.top)
    #expect(abs(shifts.reduce(0, +) - (moved.top - fragment.top)) < 0.01)
}

@MainActor
@Test(
    "An anchor in the ink below the last fragment keeps its distance to that ink when a block or a list item follows",
    arguments: [("", "\n\nNext"), ("- ", "\n- Next")]
)
func anchorInInkBelowTheLastFragmentStaysWithIt(marker: String, next: String) async throws {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style
    )
    let sinks = marker + "g\(String(repeating: "\u{0316}", count: 160)) sinks."
    document.update(text: sinks, isComplete: false)
    await document.layout.waitForLayout()
    let documentLayout = document.layout
    let fragment = try #require(documentLayout.allFragments().first)
    let bottom = fragment.top + fragment.layout.height
    try #require(try ink(of: fragment).upperBound > bottom + 40)
    documentLayout.anchor = bottom + 20
    var shifts: [CGFloat] = []
    documentLayout.onChange = { shifts.append($0) }
    document.update(text: sinks + next, isComplete: false)
    await documentLayout.waitForLayout()
    let moved = try #require(documentLayout.allFragments().first)
    #expect(shifts.reduce(0, +) == moved.top - fragment.top)
}

@MainActor
@Test("A caret on a wrapped line of Hebrew stands at the right edge of the letter after it")
func caretOnAWrappedHebrewLineStandsAtItsLetter() async throws {
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(
        text: String(repeating: "מד הלחץ השני נמצא ליד הברז הראשי. ", count: 6),
        isComplete: true
    )
    await document.layout.waitForLayout()
    let fragment = try #require(document.layout.allFragments().first)
    let text = document.layout.text(of: fragment)
    let layout = fragment.layout
    try #require(layout.lines.count > 2)
    var checked = 0
    for index in layout.text.indices where !layout.text[index].isWhitespace {
        let offset = index.utf16Offset(in: layout.text)
        let letter = try #require(layout.selectionRects(in: offset..<(offset + 1)).first).rect
        let caret = text.caretRect(at: offset)
        #expect(caret.minY == letter.minY && abs(caret.minX - letter.maxX) <= 0.5, "\(offset)")
        checked += 1
    }
    #expect(checked > 100)
}

@MainActor
@Test("A table cell with an image shows its alternative text and typesets its formulas")
func tableCellWithAnImageTypesetsItsFormulas() async throws {
    let documentLayout = await makeLayout(
        "| ![A cat](https://example.com/cat.png) $x^2$ |\n| --- |\n| Text |"
    )
    let row = try #require(allFragments(of: documentLayout).first).layout
    #expect(row.text.contains("A cat"))
    let formula = try #require(row.formulas.first)
    #expect(!formula.showsSource)
}

/// Returns a font of 20 points that the core refuses, because a feature's value is above 255.
func refusedFont() throws -> UIFont {
    let feature: [CFString: Any] = [
        kCTFontOpenTypeFeatureTag: "cv01", kCTFontOpenTypeFeatureValue: 300,
    ]
    let descriptor = UIFont.systemFont(ofSize: 20).fontDescriptor
        .addingAttributes([.featureSettings: [feature]])
    let font = UIFont(descriptor: descriptor, size: 20)
    #expect(throws: CoreFontState.Failure.self) {
        try CoreFontState().instance(of: font)
    }
    return font
}

/// Returns a font of 20 points that mirrors its glyphs, which the core refuses too.
private func mirroredFont() -> UIFont {
    var matrix = CGAffineTransform(scaleX: -1, y: 1)
    return CTFontCreateWithName("Helvetica" as CFString, 20, &matrix) as UIFont
}

@MainActor
@Test(
    "Text in a font that the core refuses lays out as in system fonts",
    arguments: [
        "Some **bold** text.", "| A | B |\n| --- | --- |\n| c | d |", "9. One\n10. Two",
        "Some `code` here.",
    ]
)
func refusedFontGivesWayToSystemFonts(text: String) async throws {
    var lines: [[CGRect]] = []
    for font in [try refusedFont(), mirroredFont(), .systemFont(ofSize: 20)] {
        var style = TextSize.standard.style
        style.body.font = font
        style.codeSpan.font = font
        let document = DocumentStorage(
            width: LayoutSample.width,
            style: style
        )
        document.update(text: text, isComplete: true)
        await document.layout.waitForLayout()
        let layouts = document.layout.allFragments().map(\.layout)
        for layout in layouts {
            let runs = layout.glyphRuns(lines: layout.lines.indices)
            #expect(!runs.isEmpty)
        }
        lines.append(layouts.flatMap { $0.lines.map(\.bounds) })
    }
    #expect(lines[0] == lines[2])
    #expect(lines[1] == lines[2])
}

@MainActor
@Test("A formula shows its source beside a code span in a font that the core refuses")
func formulaBesideARefusedFontShowsItsSource() async throws {
    var style = TextSize.standard.style
    style.codeSpan.font = try refusedFont()
    let document = DocumentStorage(width: LayoutSample.width, style: style)
    document.update(text: "Some `code` and $x^2$.", isComplete: true)
    await document.layout.waitForLayout()
    let layout = try #require(document.layout.allFragments().first).layout
    #expect(try #require(layout.formulas.first).showsSource)
    let glyphCount = layout.glyphRuns(lines: 0..<1).reduce(0) { $0 + $1.glyphs.count }
    #expect(glyphCount >= "Some code and x^2.".count)
}

@MainActor
@Test("A formula typesets though the core refuses the font of code")
func refusedCodeFontLeavesFormulasTypeset() async throws {
    var style = TextSize.standard.style
    style.codeSpan.font = try refusedFont()
    let document = DocumentStorage(width: LayoutSample.width, style: style)
    document.update(text: "Some $x^2$.", isComplete: true)
    await document.layout.waitForLayout()
    let layout = try #require(document.layout.allFragments().first).layout
    #expect(layout.formulas.map(\.showsSource) == [false])
}

/// The general combining marks, those for symbols, such as an enclosing circle, and the Cyrillic
/// ones.
private let commonMarks = [0x0300...0x036F, 0x0483...0x0489, 0x20D0...0x20F0]
    .flatMap { $0.compactMap(Unicode.Scalar.init) }

/// The glyphs that Core Text draws in a font.
private struct CoreTextRun {
    let font: UIFont
    let glyphs: [CGGlyph]

    /// Returns the glyphs of a string on one line, in the fonts that UIKit picks for the characters
    /// that the string's own fonts cannot show.
    static func runs(of string: NSAttributedString) -> [CoreTextRun] {
        let string = NSMutableAttributedString(attributedString: string)
        string.fixAttributes(in: NSRange(location: 0, length: string.length))
        let line = CTLineCreateWithAttributedString(string)
        var runs: [CoreTextRun] = []
        for case let run as CTRun in CTLineGetGlyphRuns(line) as NSArray {
            let attributes = CTRunGetAttributes(run) as NSDictionary
            guard let font = attributes[NSAttributedString.Key.font] as? UIFont else {
                continue
            }
            var glyphs = [CGGlyph](repeating: 0, count: CTRunGetGlyphCount(run))
            CTRunGetGlyphs(run, CFRange(location: 0, length: 0), &glyphs)
            runs.append(CoreTextRun(font: font, glyphs: glyphs))
        }
        return runs
    }
}

/// Returns whether a run draws the box of a missing glyph, or a glyph of the last-resort font,
/// which stands for a whole range of characters.
private func drawsBox(glyphs: [CGGlyph], font: UIFont) -> Bool {
    glyphs.contains(0) || font.fontName == "LastResort"
}

@MainActor
@Test(
    "A mark draws as a box only where Core Text draws a box too",
    arguments: [
        "a", "\u{0430}", "\u{03B1}", "\u{0628}", "\u{05E9}", "\u{0915}", "\u{0E01}", "\u{4E2D}",
        "\u{1F600}", "\u{2764}\u{FE0F}", "\u{1F469}\u{200D}\u{1F4BB}", "\u{1F1EB}\u{1F1F7}",
    ]
)
func markDrawsAsABoxOnlyWhereCoreTextDrawsOne(base: String) async throws {
    let clusters = commonMarks.map { base + String($0) }
    let text = clusters.joined(separator: "\n\n")
    let fragments = allFragments(of: await makeLayout(text))
    try #require(fragments.count == clusters.count)
    let font = TextSize.standard.style.body.font
    let boxes = zip(commonMarks, zip(fragments, clusters))
        .filter { _, pair in
            let (fragment, cluster) = pair
            return fragment.layout.glyphRuns(lines: fragment.layout.lines.indices)
                .contains { drawsBox(glyphs: $0.glyphs, font: $0.font) }
                && !CoreTextRun.runs(
                    of: NSAttributedString(string: cluster, attributes: [.font: font])
                )
                .contains { drawsBox(glyphs: $0.glyphs, font: $0.font) }
        }
        .map { mark, _ in String(mark.value, radix: 16) }
    #expect(boxes.isEmpty)
    #expect(
        zip(fragments, clusters).allSatisfy {
            $0.layout.text.unicodeScalars.elementsEqual($1.unicodeScalars)
        }
    )
}

@MainActor
@Test("A link below a heading whose line box reaches past the heading's advance opens")
func linkBelowATallHeadingLineOpens() async throws {
    var style = TextSize.standard.style
    style.headings[0].lineHeight = .exact(points: 64)
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: style
    )
    document.update(text: "- # Head\n- [link](https://example.com)", isComplete: true)
    await document.layout.waitForLayout()
    let documentLayout = document.layout
    let fragments = allFragments(of: documentLayout)
    try #require(fragments.count == 2)
    let frame = try #require(fragments[1].layout.links.first?.frames.first)
        .offsetBy(dx: 0, dy: fragments[1].top)
    let point = CGPoint(x: frame.midX, y: frame.midY)
    try #require(point.y < fragments[0].top + fragments[0].layout.height)
    #expect(documentLayout.link(at: point)?.destination == "https://example.com")
}

@MainActor
@Test("A formula beside a code span makes the span's background as tall as text there does")
func backgroundCountsTheTextAroundAFormula() async throws {
    func heights(_ text: String) async throws -> [CGFloat] {
        let documentLayout = await makeLayout(text)
        let layout = try #require(
            allFragments(of: documentLayout).first?.layout as? CoreBlockLayout
        )
        let line = try #require(layout.lines.first)
        let background = try #require(
            layout.rectangles(lines: 0..<1, scale: 2).first { $0.kind == .background }
        ).frame
        return [line.baseline - background.minY, background.maxY - line.baseline]
    }
    let besideText = try await heights("`a`b")
    try #require(try await heights("`a`") != besideText)
    #expect(try await heights("`a`\\(x\\)") == besideText)
}

@MainActor
@Test("Two links side by side stay apart when only the spelling of a character tells them apart")
func linksWithEquivalentDestinationsStayApart() async throws {
    let destinations = ["https://example.com/\u{E9}", "https://example.com/e\u{301}"]
    let text = destinations.map { "[a](<\($0)>)" }.joined()
    let documentLayout = await makeLayout(text)
    let layout = try #require(allFragments(of: documentLayout).first?.layout as? CoreBlockLayout)
    let found = layout.links.map { Array($0.destination.utf8) }
    #expect(found == destinations.map { Array($0.utf8) })
}

@MainActor
@Test("The ink of a line stays out of the code-span backgrounds on the next or the previous line")
func lineInkStaysOutOfBackgroundsInItsParagraph() async throws {
    let cases = [
        ("g\(String(repeating: "\u{0316}", count: 3))\\\n`word` here.", 0, 1),
        ("`word` here.\\\nA\(String(repeating: "\u{0301}", count: 3)) rises.", 1, 0),
    ]
    for (text, inkLine, backgroundLine) in cases {
        let documentLayout = await makeLayout(text)
        let fragment = try #require(allFragments(of: documentLayout).first)
        let layout = try #require(fragment.layout as? CoreBlockLayout)
        try #require(layout.lines.count == 2)
        let background = try #require(
            layout.rectangles(lines: backgroundLine..<(backgroundLine + 1), scale: 2)
                .first { $0.kind == .background }
        ).frame
        let lines = inkLine..<(inkLine + 1)
        let top = layout.top(ofLines: lines)
        let bottom = layout.bottom(ofLines: lines)
        let canvas = InkCanvas(width: layout.width, height: bottom - top) { context in
            context.translateBy(x: 0, y: -top)
            layout.draw(lines: lines, in: context, for: TextSize.standard.traits)
        }
        let ink = try #require(canvas.inkBounds).offsetBy(dx: 0, dy: top)
        let slack = 1 / InkCanvas.scale + CoreBlockLayout.inkTolerance
        if inkLine < backgroundLine {
            #expect(ink.maxY <= background.minY + slack, "\(text.debugDescription)")
        } else {
            #expect(ink.minY >= background.maxY - slack, "\(text.debugDescription)")
        }
    }
}

@MainActor
@Test("The ink of the core's text stays clear of the ink of a block above a block that waits")
func coreInkStaysClearPastABlockThatWaits() async throws {
    let jobs = HeldJobs()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let destination = "https://example.com/" + String(repeating: "a", count: 2_100)
    document.update(
        text: "g\(String(repeating: "\u{0316}", count: 48)) sinks.\n\n[A link](\(destination))\n\n"
            + "Words here.",
        isComplete: true
    )
    document.layout.ensureLayout(in: 0..<800)
    let fragments = document.layout.allFragments()
    try #require(fragments.count == 2)
    #expect(
        try ink(of: fragments[1]).lowerBound
            >= ink(of: fragments[0]).upperBound - CoreBlockLayout.inkTolerance
    )
}

@MainActor
@Test("The ink of a list item stays clear of the block above while an earlier item waits")
func listItemInkStaysClearWhileAnEarlierItemWaits() async throws {
    let jobs = HeldJobs()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let destination = "https://example.com/" + String(repeating: "a", count: 2_100)
    document.update(
        text: "Intro words.\n\n- [A link](\(destination))\n- A"
            + "\(String(repeating: "\u{0301}", count: 24)) rises.",
        isComplete: true
    )
    let documentLayout = document.layout
    documentLayout.ensureLayout(in: (documentLayout.height - 1)..<documentLayout.height)
    documentLayout.ensureLayout(in: 0..<800)
    let fragments = document.layout.allFragments()
    try #require(fragments.count == 2)
    try #require(fragments[1].layout.text.contains("rises"))
    #expect(
        try ink(of: fragments[1]).lowerBound
            >= ink(of: fragments[0]).upperBound - CoreBlockLayout.inkTolerance
    )
}

@MainActor
@Test("Moving by lines counts a blank line that the marks of the next line rise into")
func lineMovesCountBlankLinesUnderInk() async throws {
    let documentLayout = await makeLayout(
        "a\u{2028}\u{2028}A\(String(repeating: "\u{0301}", count: 12))"
    )
    let start = try #require(documentLayout.textStart)
    #expect(documentLayout.caret(DocumentCaret(start), movedByLines: 1)?.position.offset == 2)
    #expect(documentLayout.caret(DocumentCaret(start), movedByLines: 2)?.position.offset == 3)
}

@MainActor
@Test("A point on marks that rise into a blank first line finds a character of their own line")
func characterUnderMarksInABlankFirstLineIsOnTheirLine() async throws {
    let documentLayout = await makeLayout(
        "\u{2028}[A\(String(repeating: "\u{0301}", count: 24))](https://example.com) rises."
    )
    let fragment = try #require(allFragments(of: documentLayout).first)
    let layout = fragment.layout
    try #require(layout.lines.count == 2)
    let link = try #require(layout.links.first?.frames.first)
    let blankMiddle = layout.lines[0].bounds.midY
    try #require(link.minY < blankMiddle)
    let point = CGPoint(x: link.midX, y: fragment.top + blankMiddle)
    #expect(documentLayout.link(at: point)?.destination == "https://example.com")
    #expect(documentLayout.character(at: point)?.start.offset == 1)
}

@MainActor
@Test("A point on a letter of a run that goes against its paragraph finds that letter")
func pointsFindTheLetterUnderThemAcrossDirections() async throws {
    let documentLayout = await makeLayout("a \u{05D1}\u{05D2} c")
    let fragment = try #require(allFragments(of: documentLayout).first)
    for offset in [2, 3] {
        let rect = try #require(fragment.layout.selectionRects(in: offset..<(offset + 1)).first)
            .rect
        for fraction: CGFloat in [0.2, 0.8] {
            let point = CGPoint(x: rect.minX + rect.width * fraction, y: fragment.top + rect.midY)
            let character = try #require(documentLayout.character(at: point))
            #expect(
                character.start.offset == offset && character.end.offset == offset + 1,
                "offset \(offset) at \(fraction)"
            )
        }
    }
}

@MainActor
@Test(
    "A point on the ink below a line opens that line's link when the ink of the next line is close"
)
func linkUnderSinkingMarksWinsOverTheLinkBelow() async throws {
    let documentLayout = await makeLayout(
        "[g\(String(repeating: "\u{0316}", count: 8))](https://example.com/upper)\\\n"
            + "[A\(String(repeating: "\u{0301}", count: 3))](https://example.com/lower)"
    )
    let fragment = try #require(allFragments(of: documentLayout).first)
    let layout = try #require(fragment.layout as? CoreBlockLayout)
    try #require(layout.lines.count == 2)
    let lines = 0..<1
    let top = layout.top(ofLines: lines)
    let bottom = layout.bottom(ofLines: lines)
    let canvas = InkCanvas(width: layout.width, height: bottom - top) { context in
        context.translateBy(x: 0, y: -top)
        layout.draw(lines: lines, in: context, for: TextSize.standard.traits)
    }
    let ink = try #require(canvas.inkBounds).offsetBy(dx: 0, dy: top)
    let box = layout.lines[0].bounds
    try #require(ink.maxY > box.maxY + 4)
    let letter = try #require(layout.selectionRects(in: 0..<9).first).rect
    let point = CGPoint(x: letter.midX, y: fragment.top + (box.maxY + ink.maxY) / 2)
    #expect(documentLayout.link(at: point)?.destination == "https://example.com/upper")
}

@MainActor
@Test("The ink of the core's text stays clear of a list item below an item that waits")
func coreInkStaysClearOfAListItemBelowAnItemThatWaits() async throws {
    let jobs = HeldJobs()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let destination = "https://example.com/" + String(repeating: "a", count: 2_100)
    document.update(
        text: "g\(String(repeating: "\u{0316}", count: 24)) sinks.\n\n- [A link](\(destination))\n"
            + "- Short.",
        isComplete: true
    )
    let documentLayout = document.layout
    documentLayout.ensureLayout(in: (documentLayout.height - 1)..<documentLayout.height)
    documentLayout.ensureLayout(in: 0..<800)
    let fragments = documentLayout.allFragments()
    try #require(fragments.count == 2)
    try #require(fragments[1].layout.text.contains("Short"))
    #expect(
        try ink(of: fragments[1]).lowerBound
            >= ink(of: fragments[0]).upperBound - CoreBlockLayout.inkTolerance
    )
}

@MainActor
@Test(
    "An anchor in the ink below a fragment keeps its distance to that ink when the fragment below grows",
    arguments: [("", "\n\n"), ("- ", "\n- ")]
)
func anchorInInkBelowAFragmentStaysWithIt(marker: String, separator: String) async throws {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style
    )
    let text = marker + "g\(String(repeating: "\u{0316}", count: 36)) sinks." + separator + "A"
    document.update(text: text, isComplete: false)
    await document.layout.waitForLayout()
    let documentLayout = document.layout
    let fragment = try #require(documentLayout.allFragments().first)
    let bottom = fragment.top + fragment.layout.height
    try #require(try ink(of: fragment).upperBound > bottom + 40)
    documentLayout.anchor = bottom + 20
    var shifts: [CGFloat] = []
    documentLayout.onChange = { shifts.append($0) }
    document.update(text: text + String(repeating: "\u{0301}", count: 16), isComplete: false)
    await documentLayout.waitForLayout()
    let moved = try #require(documentLayout.allFragments().first)
    #expect(shifts.reduce(0, +) == moved.top - fragment.top)
}

@MainActor
@Test("The document keeps room for the core's ink past a code card that waits for its layout")
func documentKeepsRoomForInkPastACardThatWaits() async throws {
    let jobs = HeldJobs()
    jobs.isHolding = false
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let text = "g\(String(repeating: "\u{0316}", count: 32)) sinks."
    document.update(text: text, isComplete: false)
    await document.layout.waitForLayout()
    let documentLayout = document.layout
    let fragment = try #require(documentLayout.allFragments().first)
    let bottom = try ink(of: fragment).upperBound
    try #require(bottom > fragment.top + fragment.layout.height + 40)
    jobs.isHolding = true
    document.update(text: text + "\n\n```\nlet x = 1\n", isComplete: false)
    #expect(documentLayout.height >= bottom - CoreBlockLayout.inkTolerance)
}

@MainActor
@Test(
    "An anchor in the ink that rises from a fragment into the fragment above keeps its distance to that ink when the ink grows",
    arguments: [("", "\n\n"), ("- ", "\n- ")]
)
func anchorInInkAboveAFragmentStaysWithIt(marker: String, separator: String) async throws {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style
    )
    let text = marker + "Word." + separator + "A\(String(repeating: "\u{0301}", count: 16))"
    document.update(text: text, isComplete: false)
    await document.layout.waitForLayout()
    let documentLayout = document.layout
    let fragments = documentLayout.allFragments()
    try #require(fragments.count == 2)
    let boxBottom = fragments[0].top + fragments[0].layout.height
    let inkTop = max(try ink(of: fragments[1]).lowerBound, try ink(of: fragments[0]).upperBound)
    try #require(inkTop < boxBottom - 1)
    documentLayout.anchor = (inkTop + boxBottom) / 2
    var shifts: [CGFloat] = []
    documentLayout.onChange = { shifts.append($0) }
    document.update(text: text + String(repeating: "\u{0301}", count: 16), isComplete: false)
    await documentLayout.waitForLayout()
    let moved = try #require(documentLayout.allFragments().last)
    try #require(moved.top > fragments[1].top)
    #expect(shifts.reduce(0, +) == moved.top - fragments[1].top)
}

@MainActor
@Test("A link that starts inside a ligature draws its letter apart, in its color")
func linkInsideALigatureSplitsIt() async throws {
    var style = TextSize.standard.style
    style.body.font = try #require(UIFont(name: "HelveticaNeue", size: 17))
    var glyphCounts: [Int] = []
    for text in ["f[i](https://example.com)", "[fi](https://example.com)"] {
        let document = DocumentStorage(
            width: LayoutSample.width,
            style: style
        )
        document.update(text: text, isComplete: true)
        await document.layout.waitForLayout()
        let fragment = try #require(document.layout.allFragments().first)
        let layout = try #require(fragment.layout as? CoreBlockLayout)
        glyphCounts.append(
            layout.glyphRuns(lines: 0..<1).filter { $0.color == style.link.color }
                .reduce(0) { $0 + $1.glyphs.count }
        )
        let frame = try #require(layout.links.first?.frames.first)
        let letters = try #require(layout.selectionRects(in: layout.links[0].range).first).rect
        #expect(abs(frame.minX - letters.minX) < 0.01 && abs(frame.maxX - letters.maxX) < 0.01)
    }
    #expect(glyphCounts == [1, 1])
}

@MainActor
@Test("Each link inside a ligature draws its letter apart, wherever a word breaks across lines")
func linksInsideLigaturesSplitThemWhereverLinesBreak() async throws {
    var style = TextSize.standard.style
    style.body.font = try #require(UIFont(name: "Palatino-Roman", size: 17))
    for width in stride(from: CGFloat(12), to: 24, by: 0.25) {
        let document = DocumentStorage(width: width, style: style)
        document.update(
            text: "f[i](https://example.com/a)f[i](https://example.com/b)",
            isComplete: true
        )
        await document.layout.waitForLayout()
        let layout = try #require(document.layout.allFragments().first).layout
        let linkGlyphs = layout.glyphRuns(lines: layout.lines.indices)
            .filter { $0.color == style.link.color }
            .reduce(0) { $0 + $1.glyphs.count }
        #expect(linkGlyphs == 2, "\(width)")
    }
}

@MainActor
@Test("A letter after a link opens nothing where a wrapped word joins it to the link's last letter")
func letterThatWrapsBesideALinkStaysPlain() async throws {
    var style = TextSize.standard.style
    style.body.font = try #require(UIFont(name: "HoeflerText-Regular", size: 17))
    for width in stride(from: CGFloat(20), to: 50, by: 0.5) {
        let document = DocumentStorage(width: width, style: style)
        document.update(text: "f[faff](https://example.com)f", isComplete: true)
        await document.layout.waitForLayout()
        let layout = try #require(document.layout.allFragments().first).layout
        let letter = try #require(layout.selectionRects(in: 5..<6).first).rect
        let frames = try #require(layout.links.first).frames
        let center = CGPoint(x: letter.midX, y: letter.midY)
        #expect(!frames.contains { $0.contains(center) }, "\(width)")
    }
}

@MainActor
@Test("A letter after a link that divides a ligature does not join the link's letter")
func letterAfterALinkInsideALigatureStaysPlain() async throws {
    var style = TextSize.standard.style
    style.body.font = try #require(UIFont(name: "HelveticaNeue", size: 17))
    let document = DocumentStorage(width: LayoutSample.width, style: style)
    document.update(text: "Schif[f](https://example.com)fahrt", isComplete: true)
    await document.layout.waitForLayout()
    let layout = try #require(document.layout.allFragments().first).layout
    let link = try #require(layout.links.first)
    let letter = try #require(layout.selectionRects(in: link.range).first).rect
    let frame = try #require(link.frames.first)
    #expect(abs(frame.minX - letter.minX) < 0.01 && abs(frame.maxX - letter.maxX) < 0.01)
    let glyphs = layout.glyphRuns(lines: 0..<1).reduce(0) { $0 + $1.glyphs.count }
    #expect(glyphs == "Schifffahrt".count)
}

@MainActor
@Test("Letters that a fallback font joins across a code span lay out in the fonts of the style")
func ligatureAcrossRunsOfOneFallbackFontIsDivided() async throws {
    var style = TextSize.standard.style
    style.body.font = try #require(UIFont(name: "Helvetica", size: 17))
    style.codeSpan.font = UIFont(name: "Symbol", size: 17)
    let document = DocumentStorage(width: LayoutSample.width, style: style)
    document.update(text: "f`i`", isComplete: true)
    await document.layout.waitForLayout()
    let layout = try #require(document.layout.allFragments().first?.layout as? CoreBlockLayout)
    #expect(layout.simplification == .none)
    #expect(layout.glyphRuns(lines: 0..<1).reduce(0) { $0 + $1.glyphs.count } == 2)
}

@MainActor
@Test("A link inside a ligature of Geeza Pro leaves its letters joined")
func linkInsideAGeezaProLigatureLeavesItsLettersJoined() async throws {
    var style = TextSize.standard.style
    style.body.font = try #require(UIFont(name: "GeezaPro", size: 17))
    var glyphs: [[CGGlyph]] = []
    for text in ["ل[له](https://example.com)", "لله"] {
        let document = DocumentStorage(
            width: LayoutSample.width,
            style: style
        )
        document.update(text: text, isComplete: true)
        await document.layout.waitForLayout()
        let layout = try #require(document.layout.allFragments().first).layout
        glyphs.append(layout.glyphRuns(lines: 0..<1).flatMap(\.glyphs))
    }
    #expect(glyphs[0] == glyphs[1])
}

@MainActor
@Test(
    "A link that starts or ends inside the ligature of lam and alef lays out with the core and opens from each pixel in its color",
    arguments: [
        "اكتب ل[أحمد](https://example.com) اليوم.",
        "[الأعمال ل](https://example.com)إنجاز العمل.",
        "ل[أ](https://example.com)نا و[ل](https://example.com)أن",
    ]
)
func linkInsideLamAlefOpensFromItsColor(text: String) async throws {
    let documentLayout = await makeLayout(text)
    let fragment = try #require(allFragments(of: documentLayout).first)
    let layout = try #require(fragment.layout as? CoreBlockLayout)
    let canvas = InkCanvas(width: layout.width, height: layout.height) { context in
        layout.draw(lines: layout.lines.indices, in: context, for: .standard)
    }
    var painted = 0
    var closed: [CGPoint] = []
    for row in 0..<canvas.pixelHeight {
        for column in 0..<canvas.pixelWidth {
            let offset = (row * canvas.pixelWidth + column) * 4
            guard canvas.pixels[offset + 2] > canvas.pixels[offset] + 60 else {
                continue
            }
            let point = CGPoint(
                x: (CGFloat(column) + 0.5) / canvas.scale - InkCanvas.margin,
                y: (CGFloat(row) + 0.5) / canvas.scale - InkCanvas.margin + fragment.top
            )
            painted += 1
            if documentLayout.link(at: point) == nil {
                closed.append(point)
            }
        }
    }
    #expect(closed.isEmpty, "\(closed.count) of \(painted) pixels at \(closed.prefix(20))")
    #expect(painted > 0)
}

@MainActor
@Test("Links inside one ligature each open from their own part of it, and plain letters open none")
func linksInsideOneLigatureKeepTheirParts() async throws {
    let first = "https://example.com/first"
    let second = "https://example.com/second"
    let documentLayout = await makeLayout(
        "ا[ل](\(first))ل[ه](\(second)) [ل](\(first))[أ](\(second))"
    )
    let fragment = try #require(allFragments(of: documentLayout).first)
    let layout = try #require(fragment.layout as? CoreBlockLayout)
    func destination(at offset: Int) throws -> String? {
        let rect = try #require(layout.selectionRects(in: offset..<(offset + 1)).first?.rect)
        return documentLayout.link(at: CGPoint(x: rect.midX, y: rect.midY + fragment.top))?
            .destination
    }
    let destinations = try (0..<layout.textLength).map(destination)
    #expect(destinations == [nil, first, nil, second, nil, first, second])
}

@MainActor
@Test(
    "Arabic letters that a link or a code span divides draw with the glyphs that Core Text gives them",
    arguments: [
        "ل[أَحمد](https://example.com)", "لِ[أحمد](https://example.com)", "`ل`أحمد", "ل`أحمد`",
        "`لأ`حمد",
        "\u{FBAE}ل[له](https://example.com)", "[عمل](https://example.com)ي",
    ]
)
func styleChangeDividesArabicLettersAsInCoreText(text: String) async throws {
    var style = TextSize.standard.style
    style.codeSpan.font = nil
    style.codeSpan.background = .systemGray5
    let document = DocumentStorage(width: LayoutSample.width, style: style)
    document.update(text: text, isComplete: true)
    await document.layout.waitForLayout()
    let layout = try #require(document.layout.allFragments().first).layout
    let glyphs = layout.glyphRuns(lines: 0..<1).flatMap(\.glyphs).sorted()
    let string = try ElementString(
        element: TestDocument(markdown: text).elements[0],
        style: style,
        width: LayoutSample.width
    ).string
    #expect(glyphs == CoreTextRun.runs(of: string).flatMap(\.glyphs).sorted())
}

@MainActor
@Test("A link that ends inside a cluster that the core keeps whole has a frame")
func linkInsideACoreClusterHasAFrame() async throws {
    let documentLayout = await makeLayout(
        "[\u{10A10}\u{10A3F}](https://example.com)\u{10A10} words."
    )
    let fragment = try #require(allFragments(of: documentLayout).first)
    let link = try #require(fragment.layout.links.first)
    #expect(!link.frames.isEmpty)
}

@MainActor
@Test("A code span that ends inside a cluster that the core keeps whole draws its background")
func codeSpanInsideACoreClusterDrawsItsBackground() async throws {
    var style = TextSize.standard.style
    style.codeSpan.font = nil
    style.codeSpan.color = nil
    try #require(style.codeSpan.background != nil)
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: style
    )
    document.update(text: "`\u{1B13}\u{1B44}`\u{1B31} words.", isComplete: true)
    await document.layout.waitForLayout()
    let layout = try #require(document.layout.allFragments().first).layout
    let backgrounds = layout.rectangles(lines: layout.lines.indices, scale: 3).filter {
        $0.kind == .background && $0.frame.width > 0
    }
    #expect(!backgrounds.isEmpty)
}

@MainActor
@Test(
    "A code span that ends inside a cluster that Swift or NSString splits lays out with the core",
    arguments: [
        "`\u{1B13}\u{1B44}`\u{1B31} words.",
        "`\u{11107}\u{11133}`\u{11107}\u{1112C} words.",
    ]
)
func codeSpanInsideASplitClusterLaysOutWithTheCore(text: String) async throws {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style
    )
    document.update(text: text, isComplete: true)
    await document.layout.waitForLayout()
    let fragment = try #require(document.layout.allFragments().first)
    #expect(fragment.layout is CoreBlockLayout)
}

@MainActor
@Test("A list item whose ink reaches into view stays laid out while the items below it wait")
func listItemWithInkInViewStaysLaidOut() async throws {
    let jobs = HeldJobs()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let marked = "- [Ten](https://example.com/ten) g\(String(repeating: "\u{0316}", count: 32))"
    let items = (1...9).map { "- Item \($0)." } + [marked] + (11...40).map { "- Item \($0)." }
    document.update(text: items.joined(separator: "\n"), isComplete: true)
    let documentLayout = document.layout
    documentLayout.ensureLayout(in: 0..<220)
    let fragment = try #require(
        documentLayout.allFragments().first { $0.layout.text.contains("Ten") }
    )
    let bottom = fragment.top + fragment.layout.height
    try #require(try ink(of: fragment).upperBound > bottom + 40)
    documentLayout.ensureLayout(in: (bottom + 10)..<(bottom + 230))
    #expect(documentLayout.allFragments().contains { $0.layout.text.contains("Ten") })
}

@MainActor
@Test("A list item whose ink rises into view stays laid out while the items above it wait")
func listItemWithRisingInkInViewStaysLaidOut() async throws {
    let jobs = HeldJobs()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let marked = "- [Last](https://example.com/last) A\(String(repeating: "\u{0301}", count: 120))"
    let items = (1...40).map { "- Item \($0)." } + [marked]
    document.update(text: items.joined(separator: "\n"), isComplete: true)
    let documentLayout = document.layout
    documentLayout.ensureLayout(in: (documentLayout.height - 1)..<documentLayout.height)
    let fragment = try #require(
        documentLayout.allFragments().first { $0.layout.text.contains("Last") }
    )
    try #require(documentLayout.allFragments().count == 1)
    try #require(try ink(of: fragment).lowerBound < fragment.top - 300)
    documentLayout.anchor = fragment.top - 200
    documentLayout.ensureLayout(
        in: (fragment.top - 300)..<(fragment.top - 120),
        followsAnchor: true
    )
    #expect(documentLayout.allFragments().contains { $0.layout.text.contains("Last") })
}

@MainActor
@Test("Rising ink in view above an item that waits behind a long item lays out without looping")
func risingInkAboveALongWaitingItemLaysOut() async throws {
    let jobs = HeldJobs()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let long = "- " + String(repeating: "word ", count: 500)
    let marked = "- [Last](https://example.com/last) A\(String(repeating: "\u{0301}", count: 120))"
    let items = (1...5).map { "- Item \($0)." } + [long, marked]
    document.update(text: items.joined(separator: "\n"), isComplete: true)
    let documentLayout = document.layout
    documentLayout.ensureLayout(in: (documentLayout.height - 1)..<documentLayout.height)
    let fragment = try #require(
        documentLayout.allFragments().first { $0.layout.text.contains("Last") }
    )
    try #require(documentLayout.allFragments().count == 1)
    try #require(try ink(of: fragment).lowerBound < fragment.top - 300)
    documentLayout.anchor = fragment.top - 200
    documentLayout.ensureLayout(
        in: (fragment.top - 300)..<(fragment.top - 120),
        followsAnchor: true
    )
    #expect(documentLayout.allFragments().contains { $0.layout.text.contains("Last") })
}

@MainActor
@Test(
    "Fragments laid out on the main actor below the sinking ink of a list item stay near the view"
)
func fragmentsBelowSinkingInkStayNearTheView() async throws {
    let jobs = HeldJobs()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let marked = "- [Ten](https://example.com/ten) g\(String(repeating: "\u{0316}", count: 800))"
    let items = (1...9).map { "- Item \($0)." } + [marked] + (11...200).map { "- Item \($0)." }
    document.update(text: items.joined(separator: "\n"), isComplete: true)
    let documentLayout = document.layout
    documentLayout.ensureLayout(in: 0..<220)
    let fragment = try #require(
        documentLayout.allFragments().first { $0.layout.text.contains("Ten") }
    )
    let bottom = fragment.top + fragment.layout.height
    try #require(try ink(of: fragment).upperBound > bottom + 1_000)
    let visible = (bottom + 100)..<(bottom + 350)
    documentLayout.ensureLayout(in: visible)
    #expect(documentLayout.allFragments().filter { $0.top >= visible.upperBound }.count <= 1)
}

@MainActor
@Test(
    "The ink of a paragraph that turns into a heading with a background stays inside the document until its new layout arrives"
)
func inkStaysInsideTheDocumentWhileAParagraphTurnsIntoAHeading() async throws {
    var style = TextSize.standard.style
    style.headingBackgrounds = style.headingPadding.map { _ in
        BlockBackground(color: .systemRed, cornerRadius: 0)
    }
    let jobs = HeldJobs()
    jobs.isHolding = false
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: style,
        schedule: jobs.schedule
    )
    let text = "A\(String(repeating: "\u{0301}", count: 24)) rises."
    document.update(text: text, isComplete: false)
    await document.layout.waitForLayout()
    let documentLayout = document.layout
    try #require(documentLayout.allFragments().first?.layout is CoreBlockLayout)
    jobs.isHolding = true
    document.update(text: text + "\n===\n\nNext.", isComplete: false)
    documentLayout.ensureLayout(in: 0..<800)
    let fragment = try #require(documentLayout.allFragments().first)
    try #require(fragment.layout is CoreBlockLayout)
    #expect(try ink(of: fragment).lowerBound >= -CoreBlockLayout.inkTolerance)
}

@MainActor
@Test("Ink that rises from a fragment of the core stays clear of the rule of a quote above it")
func risingInkStaysClearOfAQuoteRuleAbove() async throws {
    var style = TextSize.standard.style
    style.body.lineHeight = .exact(points: 32)
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: style
    )
    let marked = "i" + String(repeating: "\u{0301}", count: 6)
    document.update(text: "> quote\n\n\(marked)", isComplete: true)
    await document.layout.waitForLayout()
    let fragments = document.layout.allFragments()
    let quote = try #require(fragments.first { $0.layout.text.contains("quote") })
    let below = try #require(fragments.first { $0.layout.text.unicodeScalars.contains("\u{0301}") })
    try #require(quote.layout is CoreBlockLayout && below.layout is CoreBlockLayout)
    let rule = try #require(quote.layout.lines.last).bounds.maxY
    #expect(try ink(of: below).lowerBound >= quote.top + rule - CoreBlockLayout.inkTolerance)
}

@MainActor
@Test("Ink that rises from a fragment of the core stays clear of a task box above it")
func risingInkStaysClearOfATaskBoxAbove() async throws {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style
    )
    let marked = "A" + String(repeating: "\u{0301}", count: 5)
    document.update(text: "- [x] abc\n\n\(marked)", isComplete: true)
    await document.layout.waitForLayout()
    let fragments = document.layout.allFragments()
    let task = try #require(fragments.first { $0.layout.text.contains("abc") })
    let below = try #require(fragments.first { $0.layout.text.unicodeScalars.contains("\u{0301}") })
    let core = try #require(task.layout as? CoreBlockLayout)
    try #require(below.layout is CoreBlockLayout)
    let box = try #require(
        core.rectangles(lines: core.lines.indices, scale: 2).first { rectangle in
            if case .checkedTaskBox = rectangle.kind { true } else { false }
        }
    )
    let boxBottom = task.top + box.frame.maxY
    #expect(try ink(of: below).lowerBound >= boxBottom - CoreBlockLayout.inkTolerance)
}

@MainActor
@Test("A fragment of the core draws all of a task box that reaches below its lines")
func coreDrawsATaskBoxBelowItsLines() async throws {
    var style = TextSize.standard.style
    style.body.font = try #require(UIFont(name: "HelveticaNeue", size: 12))
    let document = DocumentStorage(width: LayoutSample.width, style: style)
    document.update(text: "- [ ] A", isComplete: true)
    await document.layout.waitForLayout()
    let core = try #require(document.layout.allFragments().first?.layout as? CoreBlockLayout)
    let lines = core.lines.indices
    let box = try #require(
        core.rectangles(lines: lines, scale: 2).first { rectangle in
            if case .uncheckedTaskBox = rectangle.kind { true } else { false }
        }
    )
    try #require(box.frame.maxY > core.height)
    #expect(core.top(ofLines: lines) <= box.frame.minY)
    #expect(core.bottom(ofLines: lines) >= box.frame.maxY)
}

@MainActor
@Test("A paragraph that turns into a heading with a background moves clear of ink at once")
func paragraphTurningIntoAHeadingWithABackgroundMovesClearOfInk() async throws {
    var style = TextSize.standard.style
    style.headingBackgrounds = style.headingPadding.map { _ in
        BlockBackground(color: .systemRed, cornerRadius: 0)
    }
    let jobs = HeldJobs()
    jobs.isHolding = false
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: style,
        schedule: jobs.schedule
    )
    let text = "g\(String(repeating: "\u{0316}", count: 24)) sinks.\n\nTitle"
    document.update(text: text, isComplete: false)
    await document.layout.waitForLayout()
    let documentLayout = document.layout
    let sinking = try #require(documentLayout.allFragments().first)
    try #require(sinking.layout is CoreBlockLayout)
    jobs.isHolding = true
    document.update(text: text + "\n===\n\nNext.", isComplete: false)
    let area = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
    let background = try #require(documentLayout.backgrounds(in: area).first)
    let inkBottom = try ink(of: sinking).upperBound
    #expect(background.frame.minY >= inkBottom - CoreBlockLayout.inkTolerance)
}

@MainActor
@Test("A link covers the heights that its line holds, with the tall ink of other text on the line")
func linkCoversTheHeightsOfItsLine() async throws {
    let marks = String(repeating: "\u{0316}", count: 160)
    let documentLayout = await makeLayout("[hello](https://example.com) g\(marks)")
    let fragment = try #require(allFragments(of: documentLayout).first)
    try #require(fragment.layout is CoreBlockLayout)
    let line = try #require(fragment.layout.lines.first).bounds
    let ink = try ink(of: fragment)
    try #require(ink.upperBound > fragment.top + line.maxY + 100)
    let frame = try #require(fragment.layout.links.first?.frames.first)
    #expect(frame.minY == line.minY && abs(fragment.top + frame.maxY - ink.upperBound) < 0.01)
    let point = CGPoint(x: frame.midX, y: fragment.top + line.maxY + 100)
    #expect(documentLayout.link(at: point)?.destination == "https://example.com")
}

@MainActor
@Test("A link on a line that the rising ink of the next line covers gives way to that ink")
func linkOnACoveredLineGivesWayToTheInkOverIt() async throws {
    let documentLayout = await makeLayout(
        "[\t](https://example.com/top)\u{2028}A\(String(repeating: "\u{0301}", count: 16))"
    )
    let fragment = try #require(allFragments(of: documentLayout).first)
    let layout = fragment.layout
    try #require(layout is CoreBlockLayout && layout.lines.count == 2)
    let box = layout.lines[0].bounds
    let point = CGPoint(x: box.minX + 1, y: box.midY)
    try #require(layout.heights(ofLine: 0) == box.minY..<box.maxY)
    let character = try #require(documentLayout.text(of: fragment).characterRange(at: point))
    try #require(character.lowerBound >= layout.start(ofLine: 1))
    #expect(documentLayout.link(at: CGPoint(x: point.x, y: fragment.top + point.y)) == nil)
}

@MainActor
@Test("Carets and selections on a line whose marks rise past its box cover the marks")
func caretsAndSelectionsCoverRisingInk() async throws {
    let documentLayout = await makeLayout(
        "Intro\n\nA\(String(repeating: "\u{0301}", count: 160))"
    )
    let fragments = allFragments(of: documentLayout)
    try #require(fragments.count == 2)
    let fragment = fragments[1]
    try #require(fragment.layout is CoreBlockLayout)
    let box = fragment.layout.lines[0].bounds
    let ink = try ink(of: fragment)
    let area = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 320)
    try #require(ink.lowerBound < area.maxY && fragment.top + box.minY > area.maxY)
    let caret = documentLayout.text(of: fragment).caretRect(at: 0)
    #expect(abs(fragment.top + caret.minY - ink.lowerBound) < 0.01)
    let shown = documentLayout.selectionRects(
        from: DocumentTextPosition(fragment: fragment.id, offset: 0),
        to: DocumentTextPosition(fragment: fragment.id, offset: fragment.layout.textLength),
        in: area
    ).map(\.rect)
    #expect(shown.contains { $0.width > 0 && $0.intersects(area) })
}

@MainActor
@Test("A link in a later paragraph of an element opens where its text lies")
func linkInALaterParagraphOfAnElementOpens() async throws {
    let documentLayout = await makeLayout("> Intro\n>\n> [Visit](https://example.com)")
    let fragment = try #require(allFragments(of: documentLayout).first)
    try #require(fragment.layout is CoreBlockLayout && fragment.layout.lines.count == 2)
    let line = fragment.layout.lines[1].bounds
    let frame = try #require(fragment.layout.links.first?.frames.first)
    #expect(frame.minY == line.minY && frame.maxY == line.maxY)
    let point = CGPoint(x: frame.midX, y: fragment.top + line.midY)
    #expect(documentLayout.link(at: point)?.destination == "https://example.com")
}
