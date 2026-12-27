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

/// Lays out a document in the theme of an environment with a table style.
@MainActor
private func makeLayout(
    _ text: String,
    width: CGFloat = LayoutSample.width,
    layoutDirection: LayoutDirection = .leftToRight,
    style change: @escaping @Sendable (MarkdownTable) -> MarkdownTable
) async -> DocumentLayout {
    var environment = EnvironmentValues()
    environment.layoutDirection = layoutDirection
    environment.markdownTableStyle = MarkdownTableStyleBox(TestTableStyle(change: change))
    let document = DocumentStorage(
        width: width,
        style: MarkdownTheme(environment: environment).layoutStyle()
    )
    document.update(text: text, isComplete: true)
    await document.layout.waitForLayout()
    return document.layout
}

private let prices = "Before\n\n| Gauge | Price |\n| --- | --- |\n| Optical | 85 |\n\nAfter"

@MainActor
@Test("A table takes a space of its own below its border")
func tableTakesItsSpacing() async throws {
    func space(below layout: DocumentLayout) throws -> CGFloat {
        let bounds = CGRect(x: 0, y: 0, width: layout.width, height: layout.height)
        let card = try #require(layout.cards(in: bounds).first)
        let after = try #require(layout.allFragments().last)
        return after.top - card.frame.maxY
    }
    let standard = TextSize.standard.style.blockSpacing
    #expect(try space(below: await makeLayout(prices) { $0 }) == standard)
    #expect(try space(below: await makeLayout(prices) { $0.blockSpacing(30) }) == 30)
}

@MainActor
@Test("A header row is bold in the font of its table and keeps a font of its own as it is")
func headerRowTakesItsFont() async throws {
    func fonts(of layout: DocumentLayout) -> [UIFont] {
        layout.allFragments().dropFirst().dropLast().compactMap { fragment in
            fragment.layout.glyphRuns(lines: 0..<1).first.map { $0.font as UIFont }
        }
    }
    let shared = fonts(of: await makeLayout(prices) { $0.font(.system(size: 21)) })
    try #require(shared.count == 2)
    #expect(shared.map(\.pointSize) == [21, 21])
    #expect(shared.map { $0.fontDescriptor.symbolicTraits.contains(.traitBold) } == [true, false])
    let own = fonts(
        of: await makeLayout(prices) { $0.headerFont(.system(size: 12)).font(.system(size: 21)) }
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
        let layout = await makeLayout(prices, layoutDirection: direction) {
            $0.cellPadding(.leading, 30)
        }
        let row = try #require(layout.allFragments()[1].layout as? TableRowLayout)
        #expect(row.columns.padding == BlockPadding(top: 8, left: left, bottom: 8, right: right))
    }
}

@MainActor
@Test("Neither a wide line nor wide padding takes the room of a table's text")
func cellsKeepRoomForTheirText() async throws {
    let lined = await makeLayout(prices) { $0.cellPadding(.all, 0).border(.red, width: 3) }
    let row = try #require(lined.allFragments()[1].layout as? TableRowLayout)
    #expect(row.columns.padding == BlockPadding(top: 3, left: 3, bottom: 3, right: 3))
    let padded = await makeLayout(prices, width: 80) { $0.cellPadding(.horizontal, 40) }
    let narrow = try #require(padded.allFragments()[1].layout as? TableRowLayout)
    #expect(narrow.columns.widths.allSatisfy { $0 > 20 })
}

@MainActor
@Test("The lines of a table do not overlap, so that a translucent color looks the same everywhere")
func linesOfATableMeetWithoutOverlap() async throws {
    let layout = await makeLayout(prices) { $0.border(.black.opacity(0.4), width: 3) }
    let rows = layout.allFragments().dropFirst().dropLast()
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
    let layout = await makeLayout("| A | | | B |\n| --- | --- | --- | --- |") {
        $0.cellPadding(.horizontal, 0).border(.black.opacity(0.4), width: 1 / 3)
    }
    let row = try #require(layout.allFragments().first).layout
    let lines = row.rectangles(lines: row.lines.indices, scale: 3)
        .filter { $0.kind == .rule }
        .map(\.frame.minX)
        .sorted()
    try #require(lines.count == 3)
    #expect(zip(lines, lines.dropFirst()).allSatisfy { $1 - $0 >= 1 / 3 })
}
