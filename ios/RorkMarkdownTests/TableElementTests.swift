import RorkMarkdown
import Testing
import UIKit

@MainActor
private func table(of hosted: HostedSurface) throws -> TableElement {
    try #require(
        (hosted.surface.accessibilityElements ?? []).lazy.compactMap { $0 as? TableElement }.first
    )
}

@MainActor
@Test("VoiceOver reads the cells of a table by row and column, with the links after their cell")
func tableElementsFollowRowsAndColumns() async throws {
    let text = """
        A paragraph above.

        | Gauge | Price | Notes |
        | --- | --: | --- |
        | [Tipping](https://example.com/1) | 40 € | See the [guide](https://example.com/2) |
        | Optical | | |
        """
    let hosted = try await HostedSurface(text: text, drawsTextWithMetal: false)
    var opened: [String] = []
    hosted.surface.onOpenLink = { opened.append($0) }
    #expect(hosted.surface.accessibilityElements?.count == 2)
    let table = try table(of: hosted)
    #expect(table.accessibilityContainerType == .dataTable)
    #expect(table.accessibilityRowCount() == 3)
    #expect(table.accessibilityColumnCount() == 3)
    let elements = (0..<table.accessibilityElementCount())
        .compactMap { table.accessibilityElement(at: $0) as? UIAccessibilityElement }
    #expect(
        elements.map(\.accessibilityLabel) == [
            "Gauge", "Price", "Notes",
            "Tipping", "40 €", "See the guide", "guide",
            "Optical", "", "",
        ]
    )
    #expect(elements.indices.allSatisfy { table.index(ofAccessibilityElement: elements[$0]) == $0 })
    let links = elements.filter { $0.accessibilityTraits.contains(.link) }
    #expect(links.map(\.accessibilityLabel) == ["Tipping", "guide"])
    #expect(links.allSatisfy { $0.accessibilityActivate() })
    #expect(opened == ["https://example.com/1", "https://example.com/2"])
    #expect(!elements[4].accessibilityActivate())

    let cell = try #require(table.accessibilityDataTableCellElement(forRow: 1, column: 1))
    #expect(cell === elements[4])
    #expect(cell.accessibilityRowRange() == NSRange(location: 1, length: 1))
    #expect(cell.accessibilityColumnRange() == NSRange(location: 1, length: 1))
    #expect(table.accessibilityHeaderElements(forColumn: 1)?.first === elements[1])
    #expect(table.accessibilityDataTableCellElement(forRow: 3, column: 0) == nil)
    #expect(table.accessibilityHeaderElements(forColumn: 1 << 31) == nil)
}

@MainActor
@Test("VoiceOver touches a cell that is only a link on its text and not beside it")
func activationPointOfLinkCellIsOnTheLink() async throws {
    let text = """
        | Gauge | Notes |
        | --- | --- |
        | [A](https://example.com) | Fits a small garden |
        | A tipping bucket with a level base | |
        """
    let hosted = try await HostedSurface(text: text, drawsTextWithMetal: false)
    let table = try table(of: hosted)
    let cell = try #require(
        table.accessibilityDataTableCellElement(forRow: 1, column: 0) as? UIAccessibilityElement
    )
    let surface = hosted.surface
    let origin = UIAccessibility.convertToScreenCoordinates(surface.bounds, in: surface).origin
    let middle = CGPoint(x: cell.accessibilityFrame.midX, y: cell.accessibilityFrame.midY)
    #expect(surface.link(at: CGPoint(x: middle.x - origin.x, y: middle.y - origin.y)) == nil)
    let point = cell.accessibilityActivationPoint
    #expect(surface.link(at: CGPoint(x: point.x - origin.x, y: point.y - origin.y)) != nil)
}

@MainActor
@Test("The elements of a table stay and read the latest text while the reply streams in")
func tableElementsStayWhileTextStreamsIn() async throws {
    let start = """
        | Gauge | Notes |
        | --- | --- |
        | Tipping | See [this][this] or the [guide](https://example.com/1)
        """
    let hosted = try await HostedSurface(
        text: start,
        drawsTextWithMetal: false,
        isComplete: false
    )
    var opened: [String] = []
    hosted.surface.onOpenLink = { opened.append($0) }
    let table = try table(of: hosted)
    let cell = try #require(table.accessibilityElement(at: 3) as? TableCellElement)
    let link = try #require(table.accessibilityElement(at: 4) as? UIAccessibilityElement)
    #expect(link.accessibilityLabel == "guide")
    let height = table.accessibilityFrame.height

    let more = " |\n| Optical | |\n\n[this]: https://example.com/2"
    hosted.document.update(text: start + more, isComplete: true)
    await hosted.document.layout.laidOut()
    hosted.surface.layoutIfNeeded()

    #expect(table.accessibilityFrame.height > height)
    #expect(table.accessibilityRowCount() == 3)
    #expect(table.accessibilityDataTableCellElement(forRow: 2, column: 0) != nil)
    #expect(table.accessibilityElement(at: 3) as? TableCellElement === cell)
    #expect(cell.accessibilityLabel == "See this or the guide")
    #expect(table.index(ofAccessibilityElement: link) == 5)
    #expect(link.accessibilityLabel == "guide")
    #expect(link.accessibilityActivate())
    #expect(opened == ["https://example.com/1"])
}

@MainActor
@Test("The elements of a table read and open nothing after the view has shown another reply")
func tableElementsOfAnotherReplyAreEmpty() async throws {
    let hosted = try await HostedSurface(
        text: "| Gauge | Notes |\n| --- | --- |\n| Tipping | [Guide](https://example.com/1) |",
        drawsTextWithMetal: false
    )
    let other = try await HostedSurface(
        text: "| Gauge |\n| --- |\n| [Optical](https://example.com/2) |",
        drawsTextWithMetal: false
    )
    var opened: [String] = []
    hosted.surface.onOpenLink = { opened.append($0) }
    let table = try table(of: hosted)
    let cells = [0, 1].compactMap {
        table.accessibilityDataTableCellElement(forRow: 1, column: $0) as? TableCellElement
    }
    #expect(cells.map(\.accessibilityLabel) == ["Tipping", "Guide"])

    hosted.surface.reply = other.document.layout
    #expect(table.accessibilityElementCount() == 0)
    #expect(table.accessibilityRowCount() == 0)
    #expect(cells.map(\.accessibilityLabel) == [nil, nil])
    #expect(cells.allSatisfy { !$0.accessibilityActivate() })

    hosted.surface.reply = hosted.document.layout
    #expect(cells.map(\.accessibilityLabel) == [nil, nil])
    #expect(cells.allSatisfy { !$0.accessibilityActivate() })
    #expect(opened.isEmpty)
}

@MainActor
@Test("The last rows of a table have the names of its columns before the rows above are laid out")
func headersComeWithTheLastRows() async throws {
    let header = "| Gauge | [Price](https://example.com) | `Notes` and **more** | |"
    let rows = (1...40).map { "| Row \($0) | \($0) € | Dry | None |" }
    let jobs = HeldJobs()
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    document.update(
        text: ([header, "| --- | --: | --- | --- |"] + rows).joined(separator: "\n"),
        isComplete: true
    )
    let reply = document.layout
    reply.synchronousBudget = .zero
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: reply.height)
    )
    surface.reply = reply
    reply.ensureLayout(in: (reply.height - 100)..<reply.height)
    let table = try #require(surface.accessibilityElements?.first as? TableElement)
    #expect(table.accessibilityDataTableCellElement(forRow: 40, column: 0) != nil)
    #expect(table.accessibilityDataTableCellElement(forRow: 0, column: 0) == nil)
    let headers = (0..<5).map {
        table.accessibilityHeaderElements(forColumn: $0)?.first as? TableCellElement
    }
    let names = ["Gauge", "Price", "Notes and more", "", nil]
    #expect(headers.map { $0?.accessibilityLabel } == names)

    jobs.isHolding = false
    jobs.startNext()
    await reply.laidOut()
    for column in 0..<4 {
        let cell = table.accessibilityDataTableCellElement(forRow: 0, column: column)
        #expect(cell != nil && cell === headers[column])
    }
    #expect(headers.map { $0?.accessibilityLabel } == names)
}

@MainActor
@Test("An empty cell of a table with one column has no text")
func emptyCellOfOneColumnHasNoText() async throws {
    let hosted = try await HostedSurface(
        text: "| Notes |\n| --- |\n| |",
        drawsTextWithMetal: false
    )
    let cell = try table(of: hosted).accessibilityDataTableCellElement(forRow: 1, column: 0)
    #expect((cell as? TableCellElement)?.accessibilityLabel == "")
}

@MainActor
@Test(
    "A cell that VoiceOver moves to scrolls into its table, and its frame follows the scroll",
    arguments: [false, true]
)
func focusedCellScrollsIntoItsTable(isRightToLeft: Bool) async throws {
    let word = isRightToLeft ? "מחירים" : "Prices"
    let row = "|" + String(repeating: " \(word) |", count: 8)
    let separator = "|" + String(repeating: " --- |", count: 8)
    let hosted = try await HostedSurface(
        text: [row, separator, row].joined(separator: "\n"),
        drawsTextWithMetal: false
    )
    let table = try table(of: hosted)
    let card = try #require(cards(of: hosted.surface).first)
    let shown = UIAccessibility.convertToScreenCoordinates(card.bounds, in: card)
    func cell(_ column: Int) throws -> TableCellElement {
        try #require(
            table.accessibilityDataTableCellElement(forRow: 1, column: column) as? TableCellElement
        )
    }
    let first = try cell(0)
    let last = try cell(7)
    let start = first.accessibilityFrame
    #expect(shown.insetBy(dx: -1, dy: -1).contains(start))
    #expect(!shown.intersects(last.accessibilityFrame))
    #expect(!last.accessibilityFrame.isEmpty)
    for (focused, other) in [(last, first), (first, last)] {
        focused.accessibilityElementDidBecomeFocused()
        hosted.surface.layoutIfNeeded()
        #expect(shown.insetBy(dx: -1, dy: -1).contains(focused.accessibilityFrame))
        #expect(focused.accessibilityFrame.width >= start.width - 1)
        #expect(!shown.intersects(other.accessibilityFrame))
    }
}
