import IOSurface
import RorkMarkdown
import Testing
import UIKit

extension StripTests {
    @Test(
        "Strips draw a code card on the GPU and in a snapshot with the pixels of its tiles",
        arguments: [2, 3] as [CGFloat],
        [.light, .dark] as [UIUserInterfaceStyle]
    )
    func stripsDrawCodeCardsLikeTiles(scale: CGFloat, appearance: UIUserInterfaceStyle)
        async throws
    {
        try await loadStripRenderer()
        let strips = try await HostedSurface(
            text: wideCode,
            drawsTextWithMetal: true,
            scale: scale,
            userInterfaceStyle: appearance
        )
        for offset in [0, 37] as [CGFloat] {
            try await scrollCode(of: strips, to: offset)
            try await expectCardMatchesTiles(strips, text: wideCode, offset: offset, tolerance: 3)
        }
    }

    @Test(
        "Strips draw a square code card with a border with the pixels of its tiles",
        arguments: [2, 3] as [CGFloat]
    )
    func stripsDrawSquareCardsLikeTiles(scale: CGFloat) async throws {
        try await loadStripRenderer()
        var style = TextSize.standard.style
        style.codeBlockBackground?.cornerRadius = 0
        let strips = try await HostedSurface(
            text: wideCode,
            drawsTextWithMetal: true,
            style: style,
            scale: scale
        )
        try await expectCardMatchesTiles(strips, text: wideCode, offset: 0, style: style)
    }

    @Test("Strips draw a code card inside a list with the pixels of its tiles")
    func stripsDrawNestedCardsLikeTiles() async throws {
        try await loadStripRenderer()
        let text = "1. ```swift\n   let greeting = \"\(longLine)\"\n   ```\n2. Text"
        let strips = try await HostedSurface(text: text, drawsTextWithMetal: true)
        #expect(try #require(firstCard(of: strips.surface)).frame.minX > 0)
        for offset in [0, 37] as [CGFloat] {
            try await scrollCode(of: strips, to: offset)
            try await expectCardMatchesTiles(strips, text: text, offset: offset)
        }
    }

    @Test("Tiles draw a card throughout a sideways drag, and strips draw it where the drag ends")
    func tilesDrawACardThroughoutADrag() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(text: wideCode, drawsTextWithMetal: true)
        let card = try #require(firstCard(of: hosted.surface))
        let cardStrips = hosted.surface.stripFrames.values.count { $0.intersects(card.frame) }
        let rendered = StripCache.shared.statistics.stripsRendered
        card.touchDown()
        await settle(hosted)
        try expectCodeShownOnce(card, of: hosted, inTiles: false)
        #expect(card.contentView.isHidden)
        for step in 1...150 {
            moveCode(of: card, to: CGFloat(step) * 8, in: hosted)
            try expectCodeShownOnce(card, of: hosted, inTiles: true)
        }
        #expect(StripCache.shared.statistics.stripsRendered == rendered)
        card.touchUp()
        await settle(hosted)
        try expectCodeShownOnce(card, of: hosted, inTiles: false)
        #expect(cardStrips > 0)
        #expect(StripCache.shared.statistics.stripsRendered - rendered == cardStrips)
        try await expectCardMatchesTiles(hosted, text: wideCode, offset: 1_200)
    }

    @Test("A pull past the start of a card's code shows the code once in each frame")
    func pullPastTheStartShowsTheCodeOnce() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(text: wideCode, drawsTextWithMetal: true)
        let card = try #require(firstCard(of: hosted.surface))
        let rendered = StripCache.shared.statistics.stripsRendered
        card.touchDown()
        for offset in [-8, -16, -32, -64, -24, 0] as [CGFloat] {
            moveCode(of: card, to: offset, in: hosted)
            try expectCodeShownOnce(card, of: hosted, inTiles: true)
        }
        card.touchUp()
        await settle(hosted)
        #expect(StripCache.shared.statistics.stripsRendered == rendered)
        try await expectCardMatchesTiles(hosted, text: wideCode, offset: 0)
    }

    @Test("A card with a translucent background keeps its tiles only if its code is wider than it")
    func wideTranslucentCardKeepsItsTiles() async throws {
        try await loadStripRenderer()
        var style = TextSize.standard.style
        style.codeBlockBackground?.color = UIColor.gray.withAlphaComponent(0.25)
        let hosted = try await HostedSurface(text: wideCode, drawsTextWithMetal: true, style: style)
        let card = try #require(firstCard(of: hosted.surface))
        try expectCodeShownOnce(card, of: hosted, inTiles: true)
        card.touchDown()
        for step in 1...12 {
            moveCode(of: card, to: CGFloat(step) * 8, in: hosted)
            try expectCodeShownOnce(card, of: hosted, inTiles: true)
        }
        card.touchUp()
        await settle(hosted)
        try expectCodeShownOnce(card, of: hosted, inTiles: true)
        try await expectCardMatchesTiles(
            hosted,
            text: wideCode,
            offset: 96,
            drawsWithStrips: false,
            style: style
        )
        let narrow = "```swift\nlet answer = 42\n```"
        let fitting = try await HostedSurface(text: narrow, drawsTextWithMetal: true, style: style)
        try await expectCardMatchesTiles(fitting, text: narrow, offset: 0, style: style)
    }

    @Test("A dark mode switch during a drag ends with the card's code in dark colors")
    func darkModeSwitchDuringADragEndsInDarkColors() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(text: wideCode, drawsTextWithMetal: true)
        let card = try #require(firstCard(of: hosted.surface))
        await drag(card, of: hosted, to: 96)
        hosted.surface.traitOverrides.userInterfaceStyle = .dark
        await settle(hosted)
        card.touchUp()
        await settle(hosted)
        try await expectCardMatchesTiles(hosted, text: wideCode, offset: 96)
    }

    @Test("Code that streams into a card during a drag ends where the drag stopped")
    func codeStreamingDuringADragEndsWhereTheDragStopped() async throws {
        try await loadStripRenderer()
        let marker = try #require(wideCode.range(of: "let answer = 42\n"))
        let start = String(wideCode.prefix(upTo: marker.upperBound))
        let hosted = try await HostedSurface(
            text: start,
            drawsTextWithMetal: true,
            isComplete: false
        )
        let card = try #require(firstCard(of: hosted.surface))
        await drag(card, of: hosted, to: 96)
        let streamed = start + "let more = answer * 2\n"
        hosted.document.update(text: streamed, isComplete: false)
        await hosted.document.layout.laidOut()
        await settle(hosted)
        hosted.surface.frame.size.height = hosted.document.layout.height
        hosted.scrollView.contentSize = hosted.surface.frame.size
        await settle(hosted)
        try expectCodeShownOnce(card, of: hosted, inTiles: true)
        card.touchUp()
        await settle(hosted)
        try await expectCardMatchesTiles(hosted, text: streamed, offset: 96, isComplete: false)
    }

    @Test("A scroll of the reply while a dragged card waits for strips shows all of its code")
    func scrollDuringAWaitShowsAllOfADraggedCard() async throws {
        try await loadStripRenderer()
        let lines = Array(repeating: "let greeting = \"\(longLine)\"", count: 60)
        let hosted = try await HostedSurface(
            text: "```swift\n" + lines.joined(separator: "\n") + "\n```",
            drawsTextWithMetal: true,
            preparesGlyphRuns: true,
            viewportHeight: 300
        )
        let card = try #require(firstCard(of: hosted.surface))
        try expectCodeShownOnce(card, of: hosted, inTiles: false)
        await drag(card, of: hosted, to: 96)
        let tile = try #require(card.contentView.layer.sublayers?.first)
        let edge = card.contentView.convert(tile.frame, to: hosted.surface).maxY
        hosted.scrollView.contentOffset.y = edge - 320
        await settle(hosted)
        hosted.surface.stripWaitLimit = 60
        hosted.surface.traitOverrides.userInterfaceStyle = .dark
        hosted.surface.layoutIfNeeded()
        hosted.scrollView.contentOffset.y += 60
        hosted.surface.layoutIfNeeded()
        CATransaction.flush()
        try expectCodeShownOnce(card, of: hosted, inTiles: true)
    }

    @Test(
        "Turning Metal off while a card is touched leaves the card to its tiles at once",
        arguments: [0, 96] as [CGFloat]
    )
    func turningMetalOffDuringATouchLeavesTheCardToTiles(offset: CGFloat) async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(text: wideCode, drawsTextWithMetal: true)
        let card = try #require(firstCard(of: hosted.surface))
        await drag(card, of: hosted, to: offset)
        hosted.surface.drawsTextWithMetal = false
        hosted.surface.layoutIfNeeded()
        CATransaction.flush()
        try expectCodeShownOnce(card, of: hosted, inTiles: true)
        #expect(!card.contentView.isHidden)
        #expect(card.layer.backgroundColor != nil)
        card.touchUp()
        await settle(hosted)
        try await expectCardMatchesTiles(
            hosted,
            text: wideCode,
            offset: offset,
            drawsWithStrips: false
        )
    }

    @Test("A narrower view during a drag shows the card's code once until strips draw it again")
    func narrowerViewDuringADragShowsTheCodeOnce() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(text: wideCode, drawsTextWithMetal: true)
        let layout = hosted.document.layout
        let card = try #require(firstCard(of: hosted.surface))
        await drag(card, of: hosted, to: 96)
        let width = card.frame.width
        hosted.surface.frame.size.width -= 40
        for offset in [104, 112, 120] as [CGFloat] {
            moveCode(of: card, to: offset, in: hosted)
            try expectCodeShownOnce(card, of: hosted, inTiles: true)
        }
        await layout.laidOut()
        for offset in [128, 136, 144] as [CGFloat] {
            moveCode(of: card, to: offset, in: hosted)
            try expectCodeShownOnce(card, of: hosted, inTiles: true)
            await settle(hosted)
            try expectCodeShownOnce(card, of: hosted, inTiles: true)
        }
        #expect(card.frame.width == width - 40)
        card.touchUp()
        await settle(hosted)
        #expect(hosted.surface.countStaleVisibleStrips() == 0)
        try expectCodeShownOnce(card, of: hosted, inTiles: false)
    }

    @Test("A narrower view right after a drag ends shows the card's code once where it stopped")
    func narrowerViewAfterADragShowsTheCodeOnce() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(text: wideCode, drawsTextWithMetal: true)
        let layout = hosted.document.layout
        let card = try #require(firstCard(of: hosted.surface))
        await drag(card, of: hosted, to: 96)
        card.touchUp()
        hosted.surface.layoutIfNeeded()
        hosted.surface.frame.size.width -= 40
        hosted.surface.layoutIfNeeded()
        CATransaction.flush()
        try expectCodeShownOnce(card, of: hosted, inTiles: true)
        await layout.laidOut()
        hosted.surface.layoutIfNeeded()
        CATransaction.flush()
        try expectCodeShownOnce(card, of: hosted)
        await settle(hosted)
        try expectCodeShownOnce(card, of: hosted, inTiles: false)
        #expect(card.scrollView.contentOffset.x == 96)
        #expect(hosted.surface.countStaleVisibleStrips() == 0)
    }

    @Test("A card gets narrower with its reply before its code is laid out again")
    func cardGetsNarrowerWithItsReply() async throws {
        try await loadStripRenderer()
        let jobs = HeldJobs()
        jobs.isHolding = false
        let hosted = try await HostedSurface(text: wideCode, drawsTextWithMetal: true, jobs: jobs)
        let card = try #require(firstCard(of: hosted.surface))
        let width = card.frame.width
        try expectCodeShownOnce(card, of: hosted, inTiles: false)
        jobs.isHolding = true
        hosted.surface.setsReplyWidth = false
        hosted.document.layout.setWidth(hosted.surface.bounds.width - 40)
        try #require(hosted.surface.countStaleVisibleStrips() > 0)
        hosted.surface.setNeedsLayout()
        await settle(hosted)
        #expect(card.frame.width == width - 40)
        #expect(hosted.surface.countStaleVisibleStrips() == 0)
        try expectCodeShownOnce(card, of: hosted)
        jobs.isHolding = false
        while jobs.isHoldingAJob {
            jobs.startNext()
        }
        await hosted.document.layout.laidOut()
        await settle(hosted)
        #expect(card.frame.width == width - 40)
        try expectCodeShownOnce(card, of: hosted, inTiles: false)
    }
}

extension StripTests {
    @Test(
        "Strips draw a table with the pixels of its tiles",
        arguments: [2, 3] as [CGFloat],
        [.light, .dark] as [UIUserInterfaceStyle]
    )
    func stripsDrawTablesLikeTiles(scale: CGFloat, appearance: UIUserInterfaceStyle) async throws {
        try await loadStripRenderer()
        let nestedTable = "> 1. " + rightToLeftTable.replacing("\n", with: "\n>    ")
        for text in [narrowTable, rightToLeftTable, nestedTable] {
            let strips = try await HostedSurface(
                text: text,
                drawsTextWithMetal: true,
                scale: scale,
                userInterfaceStyle: appearance
            )
            let card = try #require(firstCard(of: strips.surface))
            #expect(card.frame.width < strips.surface.bounds.width)
            try await expectCardMatchesTiles(strips, text: text, offset: 0, hasHeader: false)
        }
    }

    @Test(
        "Strips draw a table wider than the reply on an opaque card with the pixels of its tiles",
        arguments: [false, true]
    )
    func stripsDrawWideTablesLikeTiles(isRightToLeft: Bool) async throws {
        try await loadStripRenderer()
        var style = TextSize.standard.style
        style.table.card.color = .secondarySystemBackground
        let text = wideTable(isRightToLeft: isRightToLeft)
        let strips = try await HostedSurface(text: text, drawsTextWithMetal: true, style: style)
        let start = try #require(firstCard(of: strips.surface)).scrollView.contentOffset.x
        for offset in [start, 37] {
            try await scrollCode(of: strips, to: offset)
            try await expectCardMatchesTiles(
                strips,
                text: text,
                offset: offset,
                hasHeader: false,
                tolerance: 3,
                style: style
            )
        }
    }

    @Test("Strips draw a wide display formula on an opaque card with the pixels of its tiles")
    func stripsDrawWideFormulasLikeTiles() async throws {
        try await loadStripRenderer()
        var style = TextSize.standard.style
        style.mathBlockPadding = BlockPadding(top: 10, left: 12, bottom: 10, right: 12)
        style.mathBlockBackground = BlockBackground(
            color: .secondarySystemBackground,
            cornerRadius: 12
        )
        let text = "$$\(wideFormula)$$"
        let strips = try await HostedSurface(
            text: text,
            drawsTextWithMetal: true,
            style: style,
            laysOutTextWithCore: true,
            mathDelimiters: .all
        )
        for offset in [0, 37] as [CGFloat] {
            try await scrollCode(of: strips, to: offset)
            try await expectCardMatchesTiles(
                strips,
                text: text,
                offset: offset,
                hasHeader: false,
                tolerance: 3,
                style: style,
                mathDelimiters: .all
            )
        }
    }

    @Test("Strips draw the text around wide formulas, and tiles draw each formula once")
    func tilesDrawWideFormulasBesideStrips() async throws {
        try await loadStripRenderer()
        let formula = "$$\(wideFormula)$$"
        let quote = ["A quote", formula, "with two", formula].joined(separator: "\n>\n> ")
        let text = "\(formula)\n\n> \(quote)"
        let strips = try await HostedSurface(
            text: text,
            drawsTextWithMetal: true,
            laysOutTextWithCore: true,
            mathDelimiters: .all
        )
        let tiles = try await HostedSurface(
            text: text,
            drawsTextWithMetal: false,
            laysOutTextWithCore: true,
            mathDelimiters: .all
        )
        for offset in [0, 37] as [CGFloat] {
            for hosted in [strips, tiles] {
                try #require(hosted.surface.cards.count == 3)
                for card in hosted.surface.cards {
                    card.scrollView.contentOffset.x = offset
                }
                await settle(hosted)
            }
            for card in strips.surface.cards {
                try expectCodeShownOnce(card, of: strips, inTiles: true)
            }
            #expect(strips.surface.stripFrames.isEmpty == false && strips.tileCount == 0)
            #expect(differentPixels(strips.renderedPixels(), tiles.renderedPixels()) == 0)
        }
    }

    @Test("Tiles draw a table wider than the reply whose rows have no background")
    func tilesDrawWideTablesWithoutBackground() async throws {
        try await loadStripRenderer()
        let text = wideTable(isRightToLeft: false)
        let hosted = try await HostedSurface(text: text, drawsTextWithMetal: true)
        let card = try #require(firstCard(of: hosted.surface))
        try expectCodeShownOnce(card, of: hosted, inTiles: true)
        await drag(card, of: hosted, to: 96)
        try expectCodeShownOnce(card, of: hosted, inTiles: true)
        card.touchUp()
        await settle(hosted)
        try expectCodeShownOnce(card, of: hosted, inTiles: true)
        #expect(card.scrollView.contentOffset.x == 96)
    }

    @Test(
        "A table wider than the reply shows its first column, and stays in place while it grows",
        arguments: [false, true]
    )
    func wideTableStaysInPlaceWhileItGrows(isRightToLeft: Bool) async throws {
        let text = wideTable(isRightToLeft: isRightToLeft)
        let rows = text.split(separator: "\n")
        let start = rows.prefix(4).joined(separator: "\n")
        let widerRow = rows[4].replacing(" |", with: " mm |")
        let hosted = try await HostedSurface(
            text: start,
            drawsTextWithMetal: false,
            isComplete: false
        )
        let card = try #require(firstCard(of: hosted.surface))
        let scroll = card.scrollView
        func distanceFromFirstColumn() -> CGFloat {
            isRightToLeft
                ? scroll.contentSize.width - scroll.bounds.width - scroll.contentOffset.x
                : scroll.contentOffset.x
        }
        #expect(scroll.contentSize.width > scroll.bounds.width)
        #expect(distanceFromFirstColumn() == 0)
        scroll.contentOffset.x += isRightToLeft ? -20 : 20
        for grownText in [text, "\(text)\n\(widerRow)"] {
            let width = scroll.contentSize.width
            hosted.document.update(text: grownText, isComplete: false)
            await hosted.document.layout.laidOut()
            hosted.surface.layoutIfNeeded()
            #expect(distanceFromFirstColumn() == 20)
            #expect(scroll.contentSize.width > width)
            card.touchDown()
        }
    }

    @Test(
        "A tap finds a link where a scrolled table shows it",
        arguments: [false, true]
    )
    func linksMoveWithAScrolledTable(isRightToLeft: Bool) async throws {
        let word = isRightToLeft ? "מחירים" : "Prices"
        let destinations = (1...8).map { "https://example.com/\($0)" }
        let header = "|" + String(repeating: " \(word) |", count: 8)
        let separator = "|" + String(repeating: " --- |", count: 8)
        let links = "|" + destinations.map { " [\(word)](\($0)) |" }.joined()
        let hosted = try await HostedSurface(
            text: [header, separator, links].joined(separator: "\n"),
            drawsTextWithMetal: false
        )
        let card = try #require(firstCard(of: hosted.surface))
        card.scrollView.contentOffset.x += isRightToLeft ? -90 : 90
        hosted.surface.layoutIfNeeded()
        let unit = try #require(hosted.document.layout.allUnits().last)
        for index in 2...3 {
            let frame = try #require(unit.layout.links[index].frames.first)
                .offsetBy(dx: isRightToLeft ? 90 : -90, dy: unit.top)
            let point = CGPoint(x: frame.midX, y: frame.midY)
            #expect(hosted.surface.link(at: point)?.destination == destinations[index])
        }
    }

    @Test("A narrower view cuts off a wide table until its rows are laid out again")
    func narrowerViewCutsOffATable() async throws {
        let jobs = HeldJobs()
        jobs.isHolding = false
        let row = "|" + String(repeating: " Prices |", count: 8)
        let separator = "|" + String(repeating: " --- |", count: 8)
        let hosted = try await HostedSurface(
            text: "\(row)\n\(separator)",
            drawsTextWithMetal: false,
            jobs: jobs
        )
        try #require(!hosted.surface.clipsToBounds)
        jobs.isHolding = true
        hosted.surface.frame.size.width -= 100
        hosted.surface.layoutIfNeeded()
        let card = try #require(firstCard(of: hosted.surface))
        try #require(card.frame.maxX > hosted.surface.bounds.width)
        #expect(hosted.surface.clipsToBounds)
        jobs.isHolding = false
        while jobs.isHoldingAJob {
            jobs.startNext()
        }
        await hosted.document.layout.laidOut()
        hosted.surface.layoutIfNeeded()
        #expect(!hosted.surface.clipsToBounds)
    }

    @Test("A link in a table stays while the view waits for the strips of another block")
    func tableLinkStaysDuringAWait() async throws {
        try await loadStripRenderer()
        let hosted = try await HostedSurface(
            text: narrowTable,
            drawsTextWithMetal: true,
            isComplete: false
        )
        let layout = hosted.document.layout
        let unit = try #require(layout.allUnits().first { !$0.layout.links.isEmpty })
        let frame = try #require(unit.layout.links.first?.frames.first)
        let point = CGPoint(x: frame.midX, y: unit.top + frame.midY)
        let frames = hosted.surface.stripFrames
        let longer = narrowTable + String(repeating: " It has more text now.", count: 8)
        try await withHeldStrips {
            hosted.document.update(text: longer, isComplete: false)
            await layout.laidOut()
            hosted.surface.layoutIfNeeded()
            try #require(layout.shownHeight < layout.height)
            try #require(hosted.surface.stripFrames == frames)
            #expect(hosted.surface.link(at: point)?.destination == "https://example.com")
        }
    }

    @Test("A right-to-left table that a reader touches keeps its place when the view gets wider")
    func touchedTableStaysInPlaceInAWiderView() async throws {
        let hosted = try await HostedSurface(
            text: wideTable(isRightToLeft: true),
            drawsTextWithMetal: false
        )
        let card = try #require(firstCard(of: hosted.surface))
        card.touchDown()
        card.scrollView.contentOffset.x -= 20
        hosted.surface.frame.size.width += 60
        await settle(hosted)
        await hosted.document.layout.laidOut()
        await settle(hosted)
        #expect(card.contentOffset == -20)
    }

    @Test("A touched table that turns right to left while it streams stays in view")
    func touchedTableThatTurnsAroundStaysInView() async throws {
        let numbers = "|" + String(repeating: " 1234567890 |", count: 8)
        let separator = "|" + String(repeating: " --- |", count: 8)
        let start = [numbers, separator, ""].joined(separator: "\n")
        let hosted = try await HostedSurface(
            text: start,
            drawsTextWithMetal: false,
            isComplete: false
        )
        let card = try #require(firstCard(of: hosted.surface))
        let scrollView = card.scrollView
        card.touchDown()
        scrollView.contentOffset.x = scrollView.contentSize.width - scrollView.bounds.width
        hosted.document.update(text: start + "| מחיר |\n", isComplete: false)
        await hosted.document.layout.laidOut()
        await settle(hosted)
        let columns = try #require(
            hosted.document.layout.allUnits().first?.layout as? TableRowLayout
        )
        try #require(columns.columns.isRightToLeft)
        let end = scrollView.contentSize.width - scrollView.bounds.width
        #expect((0...end).contains(scrollView.contentOffset.x))
    }

    @Test("Strips draw a table that fits after a resize, while the reader still touches it")
    func touchedTableThatFitsLeavesItsTiles() async throws {
        try await loadStripRenderer()
        let row = "|" + String(repeating: " Prices |", count: 5)
        let separator = "|" + String(repeating: " --- |", count: 5)
        let hosted = try await HostedSurface(
            text: [row, separator, row].joined(separator: "\n"),
            drawsTextWithMetal: true
        )
        let card = try #require(firstCard(of: hosted.surface))
        await drag(card, of: hosted, to: 24)
        try expectCodeShownOnce(card, of: hosted, inTiles: true)
        hosted.surface.frame.size.width += 200
        await settle(hosted)
        await hosted.document.layout.laidOut()
        await settle(hosted)
        try expectCodeShownOnce(card, of: hosted, inTiles: false)
    }
}

/// A table that is narrower than the reply, with a cell of two lines, a link and code.
private let narrowTable = """
    A paragraph above the table.

    | Gauge | Price | Ships |
    | :-- | --: | :-: |
    | [Tipping](https://example.com)<br>bucket | 40 € | yes |
    | `optical` | 1,200 € | ~~no~~ |

    A paragraph below the table.
    """

/// A right-to-left table that is narrower than the reply.
private let rightToLeftTable = """
    A paragraph above the table.

    | שם | מחיר |
    | --- | --- |
    | תפוח | 40 |
    | לימון | 1,200 |

    A paragraph below the table.
    """

/// Returns a table that is wider than the reply, whose last row widens its columns.
private func wideTable(isRightToLeft: Bool) -> String {
    let word = isRightToLeft ? "מחירים" : "Prices"
    func row(_ cell: String) -> String {
        "|" + String(repeating: " \(cell) |", count: 8)
    }
    let separator = "|" + String(repeating: " --- |", count: 8)
    let last = row(word + word)
    return [row(word), separator, row("12"), row("7"), last].joined(separator: "\n")
}

/// A formula that is wider than a card, with fractions whose bars rectangles draw.
private let wideFormula = (1...9).map { "\\frac{x^{\($0)}}{\($0)!}" }.joined(separator: " + ")

/// Text many times wider than a card.
private let longLine = String(repeating: "A line of code far wider than the card. ", count: 8)

/// A reply with a code block whose first line is many times wider than the card, between two
/// paragraphs.
private let wideCode = """
    A paragraph above the code.

    ```swift
    let greeting = "\(longLine)"
    let answer = 42
    ```

    A paragraph below the code.
    """

/// Returns the first card that a surface shows.
@MainActor
private func firstCard(of surface: MarkdownSurfaceView) -> CardView? {
    cards(of: surface).lazy.compactMap { $0 as? CardView }.first
}

/// Lays a surface out and waits for the strips that it asks for, twice, so that a layout pass that
/// shows the first strips can ask for more.
@MainActor
private func settle(_ hosted: HostedSurface) async {
    for _ in 0..<2 {
        hosted.surface.layoutIfNeeded()
        await StripCache.shared.rendersFinished()
    }
    hosted.surface.layoutIfNeeded()
    CATransaction.flush()
}

/// Scrolls the code of a surface's first card sideways to an offset, as code does, and waits for
/// the strips that the offset needs.
@MainActor
private func scrollCode(of hosted: HostedSurface, to offset: CGFloat) async throws {
    let card = try #require(firstCard(of: hosted.surface))
    card.scrollView.contentOffset = CGPoint(x: offset, y: 0)
    await settle(hosted)
}

/// Moves a card's code sideways to an offset, as a drag does, and commits the frame that shows it,
/// without a wait for the strips that it asks for.
@MainActor
private func moveCode(of card: CardView, to offset: CGFloat, in hosted: HostedSurface) {
    card.scrollView.contentOffset = CGPoint(x: offset, y: 0)
    hosted.surface.layoutIfNeeded()
    CATransaction.flush()
}

/// Expects a surface to show all of a card's visible code once, at its scroll view's offset.
///
/// - Parameters:
///   - card: The card.
///   - hosted: The surface.
///   - inTiles: Whether tiles show the code rather than strips, or `nil` for either.
///   - sourceLocation: The line that a failure names.
/// - Throws: An error if the surface does not show the card.
@MainActor
private func expectCodeShownOnce(
    _ card: CardView,
    of hosted: HostedSurface,
    inTiles: Bool? = nil,
    sourceLocation: SourceLocation = #_sourceLocation
) throws {
    let state = try #require(
        hosted.surface.cardState(of: card),
        sourceLocation: sourceLocation
    )
    #expect(!state.isBehind, sourceLocation: sourceLocation)
    #expect(!state.isUncovered, sourceLocation: sourceLocation)
    #expect(!state.isDoubled, sourceLocation: sourceLocation)
    if let inTiles {
        #expect(state.isDrawnByTiles == inTiles, sourceLocation: sourceLocation)
    }
}

/// Touches a card's code and drags it sideways to an offset in steps of 8 points.
@MainActor
private func drag(_ card: CardView, of hosted: HostedSurface, to offset: CGFloat) async {
    card.touchDown()
    await settle(hosted)
    var current = card.scrollView.contentOffset.x
    while current < offset {
        current = min(offset, current + 8)
        card.scrollView.contentOffset = CGPoint(x: current, y: 0)
        await settle(hosted)
    }
}

/// Expects a surface that draws with strips to show its first card as the tiles of a surface
/// with the same reply do with the card's code at an offset, in a snapshot of the whole surface
/// and in the pixels that the GPU drew for the card.
///
/// The header of a code card holds views that only a snapshot draws, so the GPU's pixels are
/// compared apart from those views. They may differ by `tolerance` levels, as at a corner, where the
/// card, its border and the header row of a table each round their part of a pixel. A surface that
/// draws with tiles is compared only in a snapshot.
@MainActor
private func expectCardMatchesTiles(
    _ strips: HostedSurface,
    text: String,
    offset: CGFloat,
    isComplete: Bool = true,
    drawsWithStrips: Bool = true,
    hasHeader: Bool = true,
    tolerance: Int = 2,
    style: LayoutStyle = TextSize.standard.style,
    mathDelimiters: MarkdownMathDelimiters = []
) async throws {
    let tiles = try await HostedSurface(
        text: text,
        drawsTextWithMetal: false,
        style: style,
        isComplete: isComplete,
        scale: strips.surface.traitCollection.displayScale,
        laysOutTextWithCore: !mathDelimiters.isEmpty,
        mathDelimiters: mathDelimiters,
        userInterfaceStyle: strips.surface.traitCollection.userInterfaceStyle
    )
    try await scrollCode(of: tiles, to: offset)
    let card = try #require(firstCard(of: strips.surface))
    #expect(card.scrollView.contentOffset.x == offset)
    let expected = tiles.renderedPixels()
    #expect(differentPixels(strips.renderedPixels(), expected) == 0)
    guard drawsWithStrips else {
        return
    }
    #expect(card.contentView.layer.sublayers?.isEmpty ?? true)
    #expect(card.layer.backgroundColor == nil)
    let header = hasHeader ? CardView.headerFrames(width: card.bounds.width, style: style) : nil
    let line = header.map { header in
        let width = card.bounds.width - 2
        return CGRect(x: 1, y: header.label.maxY - 1, width: width, height: 1)
    }
    let views = [header?.label, header?.button].compactMap { $0?.insetBy(dx: -2, dy: 2) }
    let excluded = (views + [line].compactMap(\.self)).map {
        $0.offsetBy(dx: card.frame.minX, dy: card.frame.minY)
    }
    let scale = strips.surface.traitCollection.displayScale
    let width = Int(strips.surface.bounds.width * scale)
    let background =
        Int(
            ((card.frame.maxY - 12) * scale).rounded(.down) * CGFloat(width)
                + ((card.frame.maxX - 12) * scale).rounded(.down)
        ) * 4
    let drawn = stripPixels(of: strips.surface)
    let ink = countPixels(in: card.frame, excluding: excluded, of: strips.surface) { start in
        (start..<start + 3).contains {
            abs(Int(expected[$0]) - Int(expected[$0 - start + background])) > 32
        }
    }
    let different = countPixels(in: card.frame, excluding: excluded, of: strips.surface) { start in
        (start..<start + 4).contains { abs(Int(drawn[$0]) - Int(expected[$0])) > tolerance }
    }
    #expect(ink > 200)
    #expect(different == 0)
}

/// Returns the RGBA pixels, premultiplied and from the top row down, of the surfaces of a
/// view's shown strips at the display scale, where the GPU drew them.
@MainActor
private func stripPixels(of surface: MarkdownSurfaceView) -> [UInt8] {
    let scale = surface.traitCollection.displayScale
    let width = Int(surface.bounds.width * scale)
    let height = Int(surface.bounds.height * scale)
    var pixels = [UInt8](repeating: 0, count: width * height * 4)
    for case let strip as StripLayer in surface.layer.sublayers ?? [] where !strip.isHidden {
        guard let image = strip.contents.map({ $0 as AnyObject }) as? IOSurface else {
            continue
        }
        image.lock(options: .readOnly, seed: nil)
        defer { image.unlock(options: .readOnly, seed: nil) }
        let left = Int((strip.frame.minX * scale).rounded())
        let top = Int((strip.frame.minY * scale).rounded())
        let bytes = image.baseAddress.assumingMemoryBound(to: UInt8.self)
        for row in 0..<image.height where (0..<height).contains(top + row) {
            for column in 0..<image.width where (0..<width).contains(left + column) {
                let source = row * image.bytesPerRow + column * 4
                let target = ((top + row) * width + left + column) * 4
                pixels[target] = bytes[source + 2]
                pixels[target + 1] = bytes[source + 1]
                pixels[target + 2] = bytes[source]
                pixels[target + 3] = bytes[source + 3]
            }
        }
    }
    return pixels
}

/// Counts the pixels of a part of a surface, apart from some rectangles, that pass a test of
/// the offset of their first byte.
@MainActor
private func countPixels(
    in rect: CGRect,
    excluding excluded: [CGRect],
    of surface: MarkdownSurfaceView,
    where isCounted: (Int) -> Bool
) -> Int {
    let scale = surface.traitCollection.displayScale
    let width = Int(surface.bounds.width * scale)
    let rect = rect.intersection(surface.bounds)
    var count = 0
    for row in Int(rect.minY * scale)..<Int(rect.maxY * scale) {
        for column in Int(rect.minX * scale)..<Int(rect.maxX * scale) {
            let point = CGPoint(x: (CGFloat(column) + 0.5) / scale, y: (CGFloat(row) + 0.5) / scale)
            if !excluded.contains(where: { $0.contains(point) }),
                isCounted((row * width + column) * 4)
            {
                count += 1
            }
        }
    }
    return count
}
