import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown

private struct TestTableStyle: MarkdownTableStyle {
    let change: @Sendable (MarkdownTable) -> MarkdownTable

    func makeBody(configuration: Configuration) -> MarkdownTable {
        change(configuration.content)
    }
}

/// Lays out a reply in the theme of an environment with a table style.
@MainActor
private func laidOut(
    _ text: String,
    width: CGFloat = LayoutSample.width,
    layoutDirection: LayoutDirection = .leftToRight,
    style change: @escaping @Sendable (MarkdownTable) -> MarkdownTable
) async -> ReplyLayout {
    var environment = EnvironmentValues()
    environment.layoutDirection = layoutDirection
    environment.markdownTableStyle = MarkdownTableStyleBox(TestTableStyle(change: change))
    let document = ReplyDocument(
        width: width,
        style: MarkdownTheme(environment: environment).layoutStyle()
    )
    document.update(text: text, isComplete: true)
    await document.layout.laidOut()
    return document.layout
}

private let prices = "Before\n\n| Gauge | Price |\n| --- | --- |\n| Optical | 85 |\n\nAfter"

@MainActor
@Test("A table takes a space of its own below its border")
func tableTakesItsSpacing() async throws {
    func space(below reply: ReplyLayout) throws -> CGFloat {
        let bounds = CGRect(x: 0, y: 0, width: reply.width, height: reply.height)
        let card = try #require(reply.cards(in: bounds).first)
        let after = try #require(reply.allUnits().last)
        return after.top - card.frame.maxY
    }
    let standard = TextSize.standard.style.blockSpacing
    #expect(try space(below: await laidOut(prices) { $0 }) == standard)
    #expect(try space(below: await laidOut(prices) { $0.blockSpacing(30) }) == 30)
}

@MainActor
@Test("A header row is bold in the font of its table and keeps a font of its own as it is")
func headerRowTakesItsFont() async throws {
    func fonts(of reply: ReplyLayout) -> [UIFont] {
        reply.allUnits().dropFirst().dropLast().compactMap { unit in
            unit.layout.glyphRuns(lines: 0..<1).first.map { $0.font as UIFont }
        }
    }
    let shared = fonts(of: await laidOut(prices) { $0.font(.system(size: 21)) })
    try #require(shared.count == 2)
    #expect(shared.map(\.pointSize) == [21, 21])
    #expect(shared.map { $0.fontDescriptor.symbolicTraits.contains(.traitBold) } == [true, false])
    let own = fonts(
        of: await laidOut(prices) { $0.headerFont(.system(size: 12)).font(.system(size: 21)) }
    )
    #expect(own.map(\.pointSize) == [12, 21])
    #expect(own.allSatisfy { !$0.fontDescriptor.symbolicTraits.contains(.traitBold) })
}

@MainActor
@Test("The leading space of a cell lies on the side where the layout direction starts")
func cellPaddingFollowsTheLayoutDirection() async throws {
    for (direction, left, right) in [
        (LayoutDirection.leftToRight, 30 as CGFloat, 12 as CGFloat), (.rightToLeft, 12, 30),
    ] {
        let reply = await laidOut(prices, layoutDirection: direction) {
            $0.cellPadding(.leading, 30)
        }
        let row = try #require(reply.allUnits()[1].layout as? TableRowLayout)
        #expect(row.columns.padding == BlockPadding(top: 8, left: left, bottom: 8, right: right))
    }
}

@MainActor
@Test("Neither a wide line nor wide padding takes the room of a table's text")
func cellsKeepRoomForTheirText() async throws {
    let lined = await laidOut(prices) { $0.cellPadding(.all, 0).border(.red, width: 3) }
    let row = try #require(lined.allUnits()[1].layout as? TableRowLayout)
    #expect(row.columns.padding == BlockPadding(top: 3, left: 3, bottom: 3, right: 3))
    let padded = await laidOut(prices, width: 80) { $0.cellPadding(.horizontal, 40) }
    let narrow = try #require(padded.allUnits()[1].layout as? TableRowLayout)
    #expect(narrow.columns.widths.allSatisfy { $0 > 20 })
}

@Test(
    "A table whose text fits beside its padding does not wrap it or get wider than its reply",
    arguments: [
        ([110, 150], 12, 310), ([100, 100, 100], 10 / 3, 320), ([100, 100, 100], 4 / 3, 308),
        ([64, 64], 0, 311.5), ([64, 64], 1 / 3, 311.5),
    ] as [(texts: [CGFloat], padding: CGFloat, width: CGFloat)],
    [false, true]
)
func fittingTableStaysInsideItsReply(
    sample: (texts: [CGFloat], padding: CGFloat, width: CGFloat),
    isRightToLeft: Bool
) {
    let measures = sample.texts.map { TableCellMeasures(text: $0, word: $0) }
    let columns = TableColumns(
        fitting: [TableRowMeasures(cells: measures, isRightToLeft: isRightToLeft)],
        room: TableRoom(width: sample.width),
        pointSize: 53,
        padding: BlockPadding(top: 8, left: sample.padding, bottom: 8, right: sample.padding)
    )
    #expect(columns.extent.lowerBound >= 0)
    #expect(columns.extent.upperBound <= sample.width)
    #expect(zip(columns.widths, sample.texts).allSatisfy { $0 >= $1 - 0.01 })
}

@Test(
    "Columns at fractions of a point keep their text off each other and off the line at the edge",
    arguments: [
        ([900, 900], 1, 17, 311), ([900, 900], 0, 17, 311), ([900, 900], 11 / 3, 24, 908 / 3),
        ([58], 1, 17, 311.5),
    ] as [(texts: [CGFloat], padding: CGFloat, pointSize: CGFloat, width: CGFloat)],
    [false, true]
)
func columnsAtFractionsStayApart(
    sample: (texts: [CGFloat], padding: CGFloat, pointSize: CGFloat, width: CGFloat),
    isRightToLeft: Bool
) {
    let cells = sample.texts.map { TableCellMeasures(text: $0, word: 40) }
    let padding = BlockPadding(top: 1, left: sample.padding, bottom: 1, right: sample.padding)
    let columns = TableColumns(
        fitting: [TableRowMeasures(cells: cells, isRightToLeft: isRightToLeft)],
        room: TableRoom(width: sample.width),
        pointSize: sample.pointSize,
        padding: padding
    )
    #expect(!columns.scrolls)
    var left = columns.extent.lowerBound + padding.left
    let indices = Array(columns.widths.indices)
    for column in isRightToLeft ? indices.reversed() : indices {
        #expect(columns.textEdge(ofColumn: column) >= left)
        left = columns.textEdge(ofColumn: column) + columns.widths[column]
    }
    #expect(left <= columns.extent.upperBound - padding.right + 0.01)
}

@MainActor
@Test("The lines of a table do not overlap, so that a translucent color looks the same everywhere")
func linesOfATableMeetWithoutOverlap() async throws {
    let reply = await laidOut(prices) { $0.border(.black.opacity(0.4), width: 3) }
    let rows = reply.allUnits().dropFirst().dropLast()
    var lines: [CGRect] = []
    for row in rows {
        let shapes = row.layout.rectangles(lines: row.layout.lines.indices, scale: 3)
        lines += shapes.filter { $0.kind == .rule }.map { $0.frame.offsetBy(dx: 0, dy: row.top) }
    }
    try #require(lines.count == 3)
    for (index, line) in lines.enumerated() {
        #expect(lines.dropFirst(index + 1).allSatisfy { !$0.intersects(line) })
    }
}

@MainActor
@Test("Thin lines around columns without text or padding lie side by side")
func emptyColumnsKeepTheirLinesApart() async throws {
    let reply = await laidOut("| A | | | B |\n| --- | --- | --- | --- |") {
        $0.cellPadding(.horizontal, 0).border(.black.opacity(0.4), width: 1 / 3)
    }
    let row = try #require(reply.allUnits().first).layout
    let lines = row.rectangles(lines: row.lines.indices, scale: 3)
        .filter { $0.kind == .rule }
        .map(\.frame.minX)
        .sorted()
    try #require(lines.count == 3)
    #expect(zip(lines, lines.dropFirst()).allSatisfy { $1 - $0 >= 1 / 3 })
}
