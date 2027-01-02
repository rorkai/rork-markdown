import RorkMarkdown
import Testing
import UIKit

private let sum = (0..<8).map { "a_{\($0)} x^{\($0)}" }.joined(separator: " + ")
private let product = (0..<9).map { "(b_{\($0)} - y^{\($0)})" }.joined()

/// The left and right edges of a wide formula before a scroll, in points from the left edge of its
/// fragment.
private func extent(of formula: FormulaAttachment, in layout: any LayoutFragment) -> ClosedRange<
    CGFloat
> {
    let frame = layout.frames(of: [formula.range])[0].reduce(CGRect.null) { $0.union($1) }
    return frame.minX...frame.maxX
}

@MainActor
@Test("Taps, moves, selections and copies follow two formulas of an item scrolled apart")
func geometryFollowsEachScrolledFormula() async throws {
    let start = [
        "- Add up all of these parts by hand", "$$\(sum)$$", "and multiply all of the others",
        "$$\(product)$$", "then",
    ].joined(separator: "\n\n  ")
    let hosted = try await HostedSurface(
        text: start,
        isComplete: false,
        mathDelimiters: .all
    )
    let surface = hosted.surface
    let documentLayout = hosted.document.layout
    let offsets: [CGFloat] = [40, 110]
    func shownCards() -> [CardView] {
        surface.cards.sorted { $0.frame.minY < $1.frame.minY }
    }
    try #require(shownCards().count == 2)
    for (card, offset) in zip(shownCards(), offsets) {
        card.scrollView.contentOffset.x = offset
    }
    func expectGeometryFollows(_ comment: Comment) throws {
        surface.layoutIfNeeded()
        let fragment = try #require(documentLayout.allFragments().first)
        let layout = fragment.layout
        let formulas = layout.formulas
        try #require(formulas.count == 2 && layout.formulaCards.count == 2, comment)
        #expect(shownCards().prefix(2).map(\.contentOffset) == offsets, comment)
        #expect(shownCards().dropFirst(2).allSatisfy { $0.contentOffset == 0 }, comment)
        func position(_ offset: Int) throws -> UITextPosition {
            try #require(surface.position(from: surface.beginningOfDocument, offset: offset))
        }
        for (index, formula) in formulas.enumerated() {
            let frame = shownCards()[index].frame
            let extent = extent(of: formula, in: layout)
            let middle = (extent.lowerBound + extent.upperBound) / 2 - offsets[index]
            for (x, end) in [
                (middle - 8, formula.range.lowerBound), (middle + 8, formula.range.upperBound),
            ] {
                let point = CGPoint(x: x, y: frame.midY)
                try #require(frame.contains(point), comment)
                let tapped = try #require(surface.closestPosition(to: point))
                let offset = surface.offset(from: surface.beginningOfDocument, to: tapped)
                #expect(offset == end, comment)
                let above = try #require(
                    surface.closestPosition(to: CGPoint(x: x, y: frame.minY - 12))
                )
                let below = try #require(surface.position(from: above, in: .down, offset: 1))
                #expect(surface.offset(from: tapped, to: below) == 0, comment)
            }
            let selected = try #require(
                surface.textRange(
                    from: position(formula.range.lowerBound),
                    to: position(formula.range.upperBound)
                )
            )
            let shown = surface.selectionRects(for: selected).map(\.rect).filter { $0.width > 0 }
            #expect(shown.map(\.minX) == [frame.minX], comment)
            #expect(shown.map(\.maxX) == [frame.maxX], comment)
        }
        let start = try #require(documentLayout.textStart)
        let end = try #require(documentLayout.textEnd)
        let copy = documentLayout.copy(from: start, to: end).plainText
        let copied = "\n$$\(sum)$$\nand multiply all of the others\n$$\(product)$$\nthen"
        #expect(copy.contains(copied), comment)
    }
    try expectGeometryFollows("at first")

    hosted.document.update(
        text: start + " " + LayoutSamples.latin + "\n- $$\(sum)$$",
        isComplete: false
    )
    await documentLayout.waitForLayout()
    try expectGeometryFollows("after the document grew")

    surface.frame.size.width -= 40
    surface.layoutIfNeeded()
    await documentLayout.waitForLayout()
    try expectGeometryFollows("after a new width")
}

@MainActor
@Test("The card of a wide formula hides its link also at the very top of the text")
func cardHidesLinkAtTheTop() async throws {
    let hosted = try await HostedSurface(
        text: "[\\(\\frac{\(sum) + \(product)}{2}\\)](https://example.com)",
        mathDelimiters: .all
    )
    let card = try #require(hosted.surface.cards.first)
    let fragment = try #require(hosted.document.layout.allFragments().first)
    let top = fragment.verticalExtent.lowerBound
    #expect(hosted.surface.link(at: CGPoint(x: card.frame.maxX - 8, y: top)) != nil)
    #expect(hosted.surface.link(at: CGPoint(x: card.frame.maxX + 8, y: top)) == nil)
}

@MainActor
@Test("A tap and VoiceOver find a link where a scrolled formula shows it")
func linkMovesWithAScrolledFormula() async throws {
    let hosted = try await HostedSurface(
        text: "The [\\(\\frac{\(sum) + \(product)}{2}\\) here](https://example.com) is a link",
        mathDelimiters: .all
    )
    let surface = hosted.surface
    let card = try #require(surface.cards.first)
    card.scrollView.contentOffset.x = 60
    surface.layoutIfNeeded()
    #expect(surface.link(at: CGPoint(x: card.frame.maxX - 8, y: card.frame.midY)) != nil)
    #expect(surface.link(at: CGPoint(x: card.frame.maxX + 8, y: card.frame.midY)) == nil)
    let fragment = try #require(hosted.document.layout.allFragments().first)
    let frames = try #require(fragment.layout.links.first?.frames)
    try #require(frames.count == 2)
    let shown = frames[1].union(
        CGRect(x: 0, y: frames[0].minY, width: card.frame.maxX, height: 1)
    )
    let link = (surface.accessibilityElements ?? [])
        .compactMap { $0 as? UIAccessibilityElement }
        .first { $0.accessibilityTraits.contains(.link) }
    #expect(
        try #require(link).accessibilityFrame
            == UIAccessibility.convertToScreenCoordinates(shown, in: surface)
    )
}

@MainActor
@Test("The indent beside a wide formula stays selected while the formula scrolls")
func indentStaysSelectedBesideAScrolledFormula() async throws {
    for (text, comment) in [
        ("- One\n  $$\(sum)$$\n  two", "left to right" as Comment),
        ("- אחת \\(\\frac{\(sum) + \(product)}{2}\\) שתיים", "right to left"),
    ] {
        let hosted = try await HostedSurface(
            text: text,
            mathDelimiters: .all
        )
        let surface = hosted.surface
        let card = try #require(surface.cards.first)
        let whole = try #require(
            surface.textRange(from: surface.beginningOfDocument, to: surface.endOfDocument)
        )
        for offset in [0, 70] as [CGFloat] {
            card.scrollView.contentOffset.x = offset
            surface.layoutIfNeeded()
            let rects = surface.selectionRects(for: whole).map(\.rect).filter {
                $0.width > 0 && $0.midY > card.frame.minY && $0.midY < card.frame.maxY
            }
            #expect(rects.count == 2, comment)
            #expect(rects.map(\.minX).min() == 0, comment)
            #expect(rects.map(\.maxX).max() == surface.bounds.width, comment)
            #expect(rects.map(\.width).reduce(0, +) == surface.bounds.width, comment)
        }
    }
}

@MainActor
@Test("A display formula at the root lies on the card of its block only while it is too wide")
func onlyAWideDisplayFormulaHasACard() async throws {
    var style = TextSize.standard.style
    style.mathBlockBackground = BlockBackground(color: .yellow, cornerRadius: 8)
    style.mathBlockPadding = BlockPadding(top: 6, left: 10, bottom: 6, right: 10)
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: style,
        mathDelimiters: .all
    )
    let area = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 1_000)
    document.update(text: "$$a_{0} x^{0}", isComplete: false)
    await document.layout.waitForLayout()
    #expect(document.layout.cards(in: area).isEmpty)
    let box = try #require(document.layout.backgrounds(in: area).first)

    document.update(text: "$$\(sum)$$", isComplete: true)
    await document.layout.waitForLayout()
    #expect(document.layout.backgrounds(in: area).isEmpty)
    let card = try #require(document.layout.cards(in: area).first)
    let layout = try #require(document.layout.allFragments().first?.layout)
    let formula = try #require(layout.formulas.first)
    #expect(card.background == style.mathBlockBackground)
    #expect(card.frame.minX == box.frame.minX && card.frame.width == box.frame.width)
    #expect(extent(of: formula, in: layout).lowerBound == 10)
    #expect(card.content.upperBound >= extent(of: formula, in: layout).upperBound + 10)
}

@MainActor
@Test("The box of a display formula keeps its round corners when the formula gets too wide")
func displayFormulaKeepsItsRoundCornersInACard() async throws {
    var style = TextSize.standard.style
    style.mathBlockBackground = BlockBackground(color: .yellow, cornerRadius: 200)
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: style,
        mathDelimiters: .all
    )
    let area = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 1_000)
    document.update(text: "$$a_{0} x^{0}", isComplete: false)
    await document.layout.waitForLayout()
    let box = try #require(document.layout.backgrounds(in: area).first)
    #expect(box.background.cornerRadius == box.frame.height / 2)

    document.update(text: "$$\(sum)$$", isComplete: true)
    await document.layout.waitForLayout()
    let card = try #require(document.layout.cards(in: area).first)
    #expect(card.background?.cornerRadius == card.frame.height / 2)
}

@MainActor
@Test("A wide matrix scrolls with the ends of its rules, and a selection takes in all of it")
func wideMatrixKeepsItsRules() async throws {
    let cells = Array(repeating: "a_{0} + a_{1} x + a_{2} x^{2}", count: 5)
    let matrix = "$$\\begin{matrix} \\hline \(cells.joined(separator: " & ")) \\end{matrix}$$"
    for (text, background) in [("> \(matrix)", nil), (matrix, nil), (matrix, UIColor.yellow)] {
        var style = TextSize.standard.style
        style.mathBlockBackground = background.map { BlockBackground(color: $0, cornerRadius: 8) }
        let document = DocumentStorage(
            width: LayoutSample.width,
            style: style,
            mathDelimiters: .all
        )
        document.update(text: text, isComplete: true)
        await document.layout.waitForLayout()
        let area = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 1_000)
        let card = try #require(document.layout.cards(in: area).first)
        let text = document.layout.text(of: try #require(document.layout.allFragments().first))
        let formula = try #require(text.layout.formulas.first?.range)
        let whole = text.selectedAreas(in: formula).map(\.rect)
        #expect(card.content.lowerBound < (whole.first?.minX ?? 0) - 4)
        #expect(card.frame.minX == (background == nil ? card.content.lowerBound : 0))
        let start = formula.lowerBound..<(formula.lowerBound + 2)
        #expect(text.selectedAreas(in: start).map(\.rect) == whole)
    }
}

@MainActor
@Test("A selection from a wide formula to the words after it covers the formula")
func selectionPastAWideFormulaCoversIt() async throws {
    let formula = "\\(\\frac{\(sum) + \(product)}{2}\\)"
    for (text, comment) in [
        ("One \(formula) and two", "left to right" as Comment),
        ("אחת \(formula) ועוד שתיים", "right to left"),
    ] {
        let document = DocumentStorage(
            width: LayoutSample.width,
            style: TextSize.standard.style,
            mathDelimiters: .all
        )
        document.update(text: text, isComplete: true)
        await document.layout.waitForLayout()
        let fragment = try #require(document.layout.allFragments().first, comment)
        let layout = fragment.layout
        let card = try #require(layout.formulaCards.first, comment)
        let start = try #require(layout.formulas.first, comment).range.lowerBound
        let text = document.layout.text(of: fragment)
        let onCard = text.selectedAreas(in: start..<layout.textLength).map(\.rect).filter {
            $0.midY > card.frame.minY && $0.midY < card.frame.maxY
        }
        #expect((onCard.map(\.width).max() ?? 0) > LayoutSample.width, comment)
    }
}

@MainActor
@Test("A scrolled formula keeps its place in a view that turns wide and back")
func scrolledFormulaKeepsItsPlaceAcrossWidths() async throws {
    for text in ["$$\(sum)$$", "> $$\(sum)$$"] {
        let hosted = try await HostedSurface(
            text: text,
            mathDelimiters: .all
        )
        let surface = hosted.surface
        let width = surface.frame.width
        try #require(surface.cards.first).scrollView.contentOffset.x = 40
        for width in [width * 3, width] {
            surface.frame.size.width = width
            surface.layoutIfNeeded()
            await hosted.document.layout.waitForLayout()
            surface.layoutIfNeeded()
        }
        #expect(try #require(surface.cards.first).contentOffset == 40, "\(text)")
    }
}
