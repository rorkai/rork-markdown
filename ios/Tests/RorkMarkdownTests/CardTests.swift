@testable import RorkMarkdown
import Testing
import UIKit

@MainActor
@Test("Tiles draw a card's code in every frame of a sideways drag, and where the drag ends")
func tilesDrawACardThroughoutADrag() async throws {
    let hosted = try await HostedSurface(text: wideCode)
    let card = try #require(firstCard(of: hosted))
    card.touchDown()
    for step in 1...150 {
        moveContent(of: card, to: CGFloat(step) * 8, in: hosted)
        #expect(hosted.surface.tilesCoverContent(of: card) == true)
    }
    card.touchUp()
    hosted.layoutSurface()
    #expect(hosted.surface.tilesCoverContent(of: card) == true)
    try await expectNewSurfaceShowsTheSame(hosted, text: wideCode, offset: 1_200)
}

@MainActor
@Test("Tiles draw a card's code while a pull shows the space before its start")
func tilesDrawACardPulledPastItsStart() async throws {
    let hosted = try await HostedSurface(text: wideCode)
    let card = try #require(firstCard(of: hosted))
    card.touchDown()
    for offset in [-8, -16, -32, -64, -24, 0] as [CGFloat] {
        moveContent(of: card, to: offset, in: hosted)
        #expect(hosted.surface.tilesCoverContent(of: card) == true)
    }
    card.touchUp()
    hosted.layoutSurface()
    try await expectNewSurfaceShowsTheSame(hosted, text: wideCode, offset: 0)
}

@MainActor
@Test("A card pulled past its start returns to it when the touch lifts without a scroll")
func cardReturnsToItsStartWhenATouchLifts() async throws {
    let hosted = try await HostedSurface(text: wideCode)
    let card = try #require(firstCard(of: hosted))
    card.touchDown()
    moveContent(of: card, to: -64, in: hosted)
    #expect(card.contentOffset == -64)
    card.touchUp()
    hosted.layoutSurface()
    #expect(card.contentOffset == 0)
    try await expectNewSurfaceShowsTheSame(hosted, text: wideCode, offset: 0)
}

@MainActor
@Test("A dark mode switch during a drag ends with the card's code in dark colors")
func darkModeSwitchDuringADragEndsInDarkColors() async throws {
    let hosted = try await HostedSurface(text: wideCode)
    let card = try #require(firstCard(of: hosted))
    drag(card, of: hosted, to: 96)
    hosted.window.overrideUserInterfaceStyle = .dark
    hosted.layoutSurface()
    card.touchUp()
    hosted.layoutSurface()
    try await expectNewSurfaceShowsTheSame(
        hosted,
        text: wideCode,
        offset: 96,
        userInterfaceStyle: .dark
    )
}

@MainActor
@Test("Code that streams into a card during a drag ends where the drag stopped")
func codeStreamingDuringADragEndsWhereTheDragStopped() async throws {
    let marker = try #require(wideCode.range(of: "let answer = 42\n"))
    let start = String(wideCode.prefix(upTo: marker.upperBound))
    let hosted = try await HostedSurface(text: start, isComplete: false)
    let card = try #require(firstCard(of: hosted))
    drag(card, of: hosted, to: 96)
    let streamed = start + "let more = answer * 2\n"
    await hosted.update(text: streamed, isComplete: false)
    #expect(hosted.surface.tilesCoverContent(of: card) == true)
    card.touchUp()
    hosted.layoutSurface()
    try await expectNewSurfaceShowsTheSame(hosted, text: streamed, offset: 96, isComplete: false)
}

@MainActor
@Test("A card that gets narrower during a drag keeps its offset, and tiles draw its code")
func narrowerViewDuringADragKeepsTheOffset() async throws {
    let hosted = try await HostedSurface(text: wideCode)
    let card = try #require(firstCard(of: hosted))
    drag(card, of: hosted, to: 96)
    let width = card.frame.width
    hosted.surface.frame.size.width -= 40
    for offset in [104, 112, 120] as [CGFloat] {
        moveContent(of: card, to: offset, in: hosted)
        #expect(hosted.surface.tilesCoverContent(of: card) == true)
    }
    await hosted.document.layout.waitForLayout()
    for offset in [128, 136, 144] as [CGFloat] {
        moveContent(of: card, to: offset, in: hosted)
        #expect(hosted.surface.tilesCoverContent(of: card) == true)
    }
    card.touchUp()
    hosted.layoutSurface()
    #expect(card.frame.width == width - 40)
    #expect(card.scrollView.contentOffset.x == 144)
    #expect(hosted.surface.tilesCoverContent(of: card) == true)
}

@MainActor
@Test("A card gets narrower with its document before its code is laid out again")
func cardGetsNarrowerWithItsDocument() async throws {
    let jobs = HeldJobs()
    jobs.isHolding = false
    let hosted = try await HostedSurface(text: wideCode, jobs: jobs)
    let card = try #require(firstCard(of: hosted))
    let width = card.frame.width
    jobs.isHolding = true
    hosted.surface.setsDocumentWidth = false
    hosted.document.layout.setWidth(hosted.surface.bounds.width - 40)
    hosted.surface.setNeedsLayout()
    hosted.layoutSurface()
    #expect(card.frame.width == width - 40)
    #expect(hosted.surface.tilesCoverContent(of: card) == true)
    jobs.isHolding = false
    while jobs.isHoldingAJob {
        jobs.startNext()
    }
    await hosted.document.layout.waitForLayout()
    hosted.layoutSurface()
    #expect(card.frame.width == width - 40)
    #expect(hosted.surface.tilesCoverContent(of: card) == true)
}

@MainActor
@Test(
    "A table wider than the document shows its first column, and stays in place while it grows",
    arguments: [false, true]
)
func wideTableStaysInPlaceWhileItGrows(isRightToLeft: Bool) async throws {
    let text = wideTable(isRightToLeft: isRightToLeft)
    let rows = text.split(separator: "\n")
    let start = rows.prefix(4).joined(separator: "\n")
    let widerRow = rows[4].replacing(" |", with: " mm |")
    let hosted = try await HostedSurface(text: start, isComplete: false)
    let card = try #require(firstCard(of: hosted))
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
        await hosted.document.layout.waitForLayout()
        hosted.surface.layoutIfNeeded()
        #expect(distanceFromFirstColumn() == 20)
        #expect(scroll.contentSize.width > width)
        card.touchDown()
    }
}

@MainActor
@Test(
    "A column that gets wider beside a scrolled table leaves the text in its place",
    arguments: [false, true],
    [false, true]
)
func widerColumnLeavesTheTextInItsPlace(isRightToLeft: Bool, isTouched: Bool) async throws {
    let hosted = try await HostedSurface(
        text: wideTable(isRightToLeft: isRightToLeft),
        isComplete: false
    )
    let card = try #require(firstCard(of: hosted))
    if isTouched {
        card.touchDown()
    }
    card.scrollView.contentOffset.x += isRightToLeft ? -200 : 200
    hosted.layoutSurface()
    let growth = await widenFirstColumn(of: card, in: hosted, isRightToLeft: isRightToLeft)
    #expect(growth > 20)
    #expect(card.contentOffset == (isRightToLeft ? -200 - growth : 200 + growth))
}

@MainActor
@Test(
    "A page scroll of VoiceOver goes on to the same page when a column beside it gets wider",
    arguments: [UIAccessibilityScrollDirection.left, .right]
)
func pageScrollGoesOnBesideAWiderColumn(direction: UIAccessibilityScrollDirection) async throws {
    let table = try await TableThatGrows()
    try #require(table.card.scrollByPage(direction))
    guard let target = table.card.pageTarget else {
        #expect(UIAccessibility.isReduceMotionEnabled)
        return
    }
    table.grow()
    #expect(table.card.contentOffset == 200 + table.growth)
    #expect(table.card.pageTarget == (direction == .left ? target + table.growth : 0))
    #expect(table.card.scrollView.isScrollAnimating)
}

@MainActor
@Test("A page scroll that a touch stopped stays where it is when a column beside it gets wider")
func stoppedPageScrollStaysBesideAWiderColumn() async throws {
    let table = try await TableThatGrows()
    let scrollView = table.card.scrollView
    try #require(table.card.scrollByPage(.left))
    scrollView.setContentOffset(scrollView.contentOffset, animated: false)
    let offset = table.card.contentOffset
    table.grow()
    #expect(table.card.contentOffset == offset + table.growth)
    #expect(!scrollView.isScrollAnimating)
}

/// A wide table that the reader scrolled by 200 points, and the same table with a wider first
/// column.
///
/// Both are laid out before a test starts, so no frame comes between its steps.
@MainActor
private struct TableThatGrows {
    let hosted: HostedSurface
    let card: CardView
    let latest: PlacedCard
    let earlierColumns: ShownColumns

    /// How many points wider the table gets.
    let growth: CGFloat

    init() async throws {
        let text = wideTable(isRightToLeft: false)
        hosted = try await HostedSurface(text: text)
        card = try #require(firstCard(of: hosted))
        card.scrollView.contentOffset.x = 200
        func placed(in hosted: HostedSurface) throws -> PlacedCard {
            try #require(hosted.document.layout.cards(in: hosted.surface.bounds).first)
        }
        let earlier = try placed(in: hosted)
        latest = try await placed(
            in: HostedSurface(text: "\(text)\n| \(longCell(isRightToLeft: false)) |")
        )
        earlierColumns = ShownColumns(
            columns: try #require(earlier.tableColumns),
            visibleWidth: earlier.frame.width
        )
        growth = latest.content.upperBound - earlier.content.upperBound
        try #require(growth > 20)
    }

    /// Shows the table with the wider column.
    func grow() {
        card.configure(
            latest,
            frame: card.frame,
            contentOffset: card.contentOffset,
            earlierColumns: earlierColumns,
            traits: hosted.surface.traitCollection
        )
    }
}

@MainActor
@Test("A table whose column gets wider while it is off the screen comes back with the same text")
func tableComesBackWithTheSameText() async throws {
    let paragraphs = String(repeating: "A line of text.\n\n", count: 100)
    let hosted = try await HostedSurface(
        text: paragraphs + wideTable(isRightToLeft: false),
        isComplete: false
    )
    func scroll(to offset: CGFloat) {
        hosted.scrollView.contentOffset.y = offset
        hosted.surface.setNeedsLayout()
        hosted.layoutSurface()
    }
    let end = hosted.scrollView.contentSize.height - hosted.scrollView.bounds.height
    scroll(to: end)
    let card = try #require(firstCard(of: hosted))
    card.scrollView.contentOffset.x = 200
    let width = card.scrollView.contentSize.width
    scroll(to: 0)
    try #require(hosted.surface.cards.isEmpty)
    await widenFirstColumn(of: card, in: hosted, isRightToLeft: false, above: paragraphs)
    scroll(to: end)
    let latest = try #require(firstCard(of: hosted))
    #expect(latest.scrollView.contentSize.width > width + 20)
    #expect(latest.contentOffset == 200 + latest.scrollView.contentSize.width - width)
}

/// Returns a cell that is wider than every cell of ``wideTable(isRightToLeft:)``.
private func longCell(isRightToLeft: Bool) -> String {
    String(repeating: isRightToLeft ? "מחירים" : "Prices", count: 3)
}

/// Streams a row whose first cell is wider than the others of its column.
///
/// - Parameters:
///   - card: The card of the table.
///   - hosted: The surface that shows the table.
///   - isRightToLeft: Whether the table runs from right to left.
///   - paragraphs: The text above the table.
/// - Returns: How many points wider the table on the card is then.
@MainActor
@discardableResult
private func widenFirstColumn(
    of card: CardView,
    in hosted: HostedSurface,
    isRightToLeft: Bool,
    above paragraphs: String = ""
) async -> CGFloat {
    let width = card.scrollView.contentSize.width
    let table = wideTable(isRightToLeft: isRightToLeft)
    let row = "| \(longCell(isRightToLeft: isRightToLeft)) |"
    await hosted.update(text: "\(paragraphs)\(table)\n\(row)\n", isComplete: false)
    return card.scrollView.contentSize.width - width
}

@MainActor
@Test("A tap finds a link where a scrolled table shows it", arguments: [false, true])
func linksMoveWithAScrolledTable(isRightToLeft: Bool) async throws {
    let word = isRightToLeft ? "מחירים" : "Prices"
    let destinations = (1...8).map { "https://example.com/\($0)" }
    let header = "|" + String(repeating: " \(word) |", count: 8)
    let separator = "|" + String(repeating: " --- |", count: 8)
    let links = "|" + destinations.map { " [\(word)](\($0)) |" }.joined()
    let hosted = try await HostedSurface(
        text: [header, separator, links].joined(separator: "\n")
    )
    let card = try #require(firstCard(of: hosted))
    card.scrollView.contentOffset.x += isRightToLeft ? -90 : 90
    hosted.surface.layoutIfNeeded()
    let fragment = try #require(hosted.document.layout.allFragments().last)
    for index in 2...3 {
        let frame = try #require(fragment.layout.links[index].frames.first)
            .offsetBy(dx: isRightToLeft ? 90 : -90, dy: fragment.top)
        let point = CGPoint(x: frame.midX, y: frame.midY)
        #expect(hosted.surface.link(at: point)?.destination == destinations[index])
    }
}

@MainActor
@Test("A narrower view cuts off a wide table until its rows are laid out again")
func narrowerViewCutsOffATable() async throws {
    let jobs = HeldJobs()
    jobs.isHolding = false
    let row = "|" + String(repeating: " Prices |", count: 8)
    let separator = "|" + String(repeating: " --- |", count: 8)
    let hosted = try await HostedSurface(text: "\(row)\n\(separator)", jobs: jobs)
    try #require(!hosted.surface.clipsToBounds)
    jobs.isHolding = true
    hosted.surface.frame.size.width -= 100
    hosted.surface.layoutIfNeeded()
    let card = try #require(firstCard(of: hosted))
    try #require(card.frame.maxX > hosted.surface.bounds.width)
    #expect(hosted.surface.clipsToBounds)
    jobs.isHolding = false
    while jobs.isHoldingAJob {
        jobs.startNext()
    }
    await hosted.document.layout.waitForLayout()
    hosted.surface.layoutIfNeeded()
    #expect(!hosted.surface.clipsToBounds)
}

@MainActor
@Test("A right-to-left table that a reader touches keeps its place when the view gets wider")
func touchedTableStaysInPlaceInAWiderView() async throws {
    let hosted = try await HostedSurface(text: wideTable(isRightToLeft: true))
    let card = try #require(firstCard(of: hosted))
    card.touchDown()
    card.scrollView.contentOffset.x -= 20
    hosted.surface.frame.size.width += 60
    hosted.layoutSurface()
    await hosted.document.layout.waitForLayout()
    hosted.layoutSurface()
    #expect(card.contentOffset == -20)
}

@MainActor
@Test("A touched table that turns right to left while it streams stays in view")
func touchedTableThatTurnsAroundStaysInView() async throws {
    let numbers = "|" + String(repeating: " 1234567890 |", count: 8)
    let separator = "|" + String(repeating: " --- |", count: 8)
    let start = [numbers, separator, ""].joined(separator: "\n")
    let hosted = try await HostedSurface(text: start, isComplete: false)
    let card = try #require(firstCard(of: hosted))
    let scrollView = card.scrollView
    card.touchDown()
    scrollView.contentOffset.x = scrollView.contentSize.width - scrollView.bounds.width
    hosted.document.update(text: start + "| מחיר |\n", isComplete: false)
    await hosted.document.layout.waitForLayout()
    hosted.layoutSurface()
    let columns = try #require(
        hosted.document.layout.allFragments().first?.layout as? TableRowLayout
    )
    try #require(columns.columns.isRightToLeft)
    let end = scrollView.contentSize.width - scrollView.bounds.width
    #expect((0...end).contains(scrollView.contentOffset.x))
}

/// Returns a table that is wider than the document, whose last row widens its columns.
private func wideTable(isRightToLeft: Bool) -> String {
    let word = isRightToLeft ? "מחירים" : "Prices"
    func row(_ cell: String) -> String {
        "|" + String(repeating: " \(cell) |", count: 8)
    }
    let separator = "|" + String(repeating: " --- |", count: 8)
    let last = row(word + word)
    return [row(word), separator, row("12"), row("7"), last].joined(separator: "\n")
}

/// Text many times wider than a card.
private let longLine = String(repeating: "A line of code far wider than the card. ", count: 8)

/// A document with a code block whose first line is many times wider than the card, between two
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
private func firstCard(of hosted: HostedSurface) -> CardView? {
    cards(of: hosted.surface).lazy.compactMap { $0 as? CardView }.first
}

/// Moves a card's content sideways to an offset, as a drag does, and commits the frame that shows
/// it.
@MainActor
private func moveContent(of card: CardView, to offset: CGFloat, in hosted: HostedSurface) {
    card.scrollView.contentOffset = CGPoint(x: offset, y: 0)
    hosted.layoutSurface()
}

/// Touches a card and drags its content sideways to an offset in steps of 8 points.
@MainActor
private func drag(_ card: CardView, of hosted: HostedSurface, to offset: CGFloat) {
    card.touchDown()
    for current in stride(from: card.scrollView.contentOffset.x + 8, through: offset, by: 8) {
        moveContent(of: card, to: current, in: hosted)
    }
}

/// Expects a surface to show its first card at an offset, with the pixels that a new surface shows
/// after its card moved there.
///
/// - Parameters:
///   - hosted: The surface.
///   - text: The document's Markdown.
///   - offset: The horizontal content offset of the card.
///   - isComplete: Whether the document has all of its text.
///   - userInterfaceStyle: The appearance of the new surface.
///   - sourceLocation: The line that a failure names.
/// - Throws: The error from `makeWindow()`, or an issue if the new surface shows no card.
@MainActor
private func expectNewSurfaceShowsTheSame(
    _ hosted: HostedSurface,
    text: String,
    offset: CGFloat,
    isComplete: Bool = true,
    userInterfaceStyle: UIUserInterfaceStyle = .light,
    sourceLocation: SourceLocation = #_sourceLocation
) async throws {
    #expect(
        firstCard(of: hosted)?.scrollView.contentOffset.x == offset,
        sourceLocation: sourceLocation
    )
    let new = try await HostedSurface(
        text: text,
        isComplete: isComplete,
        userInterfaceStyle: userInterfaceStyle
    )
    let card = try #require(firstCard(of: new), sourceLocation: sourceLocation)
    moveContent(of: card, to: offset, in: new)
    let expected = new.renderedPixels()
    let drawn = hosted.renderedPixels()
    let ink = stride(from: 0, to: expected.count, by: 4).count { expected[$0 + 3] >= 24 }
    #expect(ink > 5_000, sourceLocation: sourceLocation)
    #expect(drawn.count == expected.count, sourceLocation: sourceLocation)
    #expect(differentPixels(drawn, expected) == 0, sourceLocation: sourceLocation)
}
