import CRorkMarkdown
import Foundation
import Testing
import UIKit

@testable import RorkMarkdown

/// Lays out the rows of a table as a document does.
private struct TableSample {
    let document: TestDocument
    var style: LayoutStyle
    var width: CGFloat

    static let padding = BlockPadding(top: 6, left: 12, bottom: 6, right: 12)

    init(
        _ markdown: String,
        size: TextSize = .standard,
        width: CGFloat = 370
    ) {
        document = TestDocument(markdown: markdown)
        var style = size.style
        style.table.cellPadding = Self.padding
        self.style = style
        self.width = width
    }

    /// Lays out every row of the table, and returns the text of each of them.
    @MainActor
    func texts() throws -> (columns: TableColumns, rows: [PlacedText]) {
        let rows = try document.texts(style: style, width: width, fonts: CoreFontState())
        return (try #require(rows.first?.layout as? TableRowLayout).columns, rows)
    }

    /// Lays out every row of the table.
    func layouts() throws -> (columns: TableColumns, rows: [TableRowLayout]) {
        let fragments = try document.fragments(style: style, width: width, fonts: CoreFontState())
        let rows = try fragments.map { try #require($0.layout as? TableRowLayout) }
        return (try #require(rows.first).columns, rows)
    }

    /// Returns a document that shows the table once it has laid it out itself.
    ///
    /// Its layout jobs never start.
    @MainActor
    func makeWaitingLayout() -> DocumentLayout {
        let jobs = HeldJobs()
        let layout = DocumentLayout(width: width, style: style, schedule: { jobs.schedule($0) })
        layout.show(document, isComplete: true)
        return layout
    }

    /// Returns the columns that the table takes in a frame that shows some rows with one line of
    /// text.
    @MainActor
    func estimatedColumns(showing rowCount: Int) throws -> TableColumns {
        let layout = makeWaitingLayout()
        let padding = style.table.cellPadding
        let rowHeight = style.tableText.font.lineHeight + padding.top + padding.bottom
        layout.ensureLayout(in: 0..<CGFloat(rowCount) * rowHeight)
        #expect(layout.isHeightEstimated)
        let row = try #require(layout.firstFragment?.layout as? TableRowLayout)
        return row.columns
    }
}

/// Streams a table into a document that lays out each step whole, and ends the document with the
/// last one.
@MainActor
private func streamedTable(_ steps: [String]) async throws -> [[TableRowLayout]] {
    let document = DocumentStorage(width: 370, style: TableSample("").style)
    var rows: [[TableRowLayout]] = []
    for step in steps {
        document.update(text: step, isComplete: step == steps.last)
        await document.layout.waitForLayout()
        rows.append(
            try document.layout.allFragments().map { try #require($0.layout as? TableRowLayout) }
        )
    }
    return rows
}

private let sentence = "A long sentence that needs more than one line in every column of a phone"

@MainActor
@Test("A caret and a selection stay in the column of their cell")
func rowPlacesOffsetsInColumns() throws {
    let sample = TableSample(
        """
        | Name | Notes | Last |
        |---|:-:|--:|
        | one | \(sentence) | 12 |
        | שלום עולם וכל מי שגר בו ועוד | שלום עולם וכל מי שגר בו ועוד מילים | one two |
        |  | [link](https://example.com) and `code` | שלום |
        """,
        width: 700
    )
    let (columns, texts) = try sample.texts()
    #expect(texts[3].layout.text == "\tlink and code\tשלום")
    for text in texts {
        let row = text.layout
        let ends = row.text.utf16.enumerated().filter { $0.element == 0x09 }.map(\.offset)
        for offset in 0...row.textLength {
            let column = ends.count { $0 < offset }
            let left = columns.textEdge(ofColumn: column) - TableSample.padding.left
            let right = left + columns.widths[column] + 24
            let caret = text.caretRect(at: offset)
            #expect((left...right).contains(caret.midX), "\(offset) in \(row.text)")
            let isBoundary =
                offset == row.textLength
                || row.characterRange(containing: offset).lowerBound == offset
            if isBoundary {
                let point = CGPoint(x: caret.minX, y: caret.midY)
                let closest = try #require(text.caret(closestTo: point))
                let found = text.caretRect(at: closest.offset, isUpstream: closest.isUpstream)
                #expect(abs(found.midX - caret.midX) < 1, "\(offset) in \(row.text)")
                #expect(found.midY == caret.midY, "\(offset) in \(row.text)")
            }
        }
        for rect in row.selectionRects(in: 0..<row.textLength).map(\.rect) {
            #expect(rect.minX >= 0 && rect.maxX <= columns.extent.upperBound)
        }
        let cells = row.selectionRects(in: 0..<row.textLength).map(\.rect)
        for (index, end) in ends.enumerated() {
            let edge = columns.textEdge(ofColumn: index + 1) - TableSample.padding.left
            let before = row.selectionRects(in: 0..<end).map(\.rect)
            #expect(before.allSatisfy { $0.maxX <= edge })
            #expect(cells.starts(with: before))
        }
    }
}

@Test(
    "A selection that goes on after a line reaches the side of its column"
)
func selectionsFillTheirColumn() throws {
    let hebrew = "שלום עולם וכל מי שגר בו ועוד מילים רבות שממשיכות לשורה הבאה"
    for alignment in [":--", ":-:", "--:"] {
        let sample = TableSample(
            "| \(sentence) | \(hebrew) |\n|\(alignment)|\(alignment)|"
        )
        let (columns, rows) = try sample.layouts()
        let row = rows[0]
        let rects = row.selectionRects(in: 0..<row.textLength)
        for (column, runsRightToLeft) in [false, true].enumerated() {
            let left = columns.textEdge(ofColumn: column)
            let right = left + columns.widths[column]
            let cell = rects.filter { $0.isRightToLeft == runsRightToLeft }.map(\.rect)
            #expect(cell.count > 2)
            #expect(cell.allSatisfy { $0.minX >= left && $0.maxX <= right })
            for rect in cell.dropLast() {
                let edge = runsRightToLeft ? rect.minX - left : rect.maxX - right
                #expect(abs(edge) < 0.01, "\(alignment) \(column)")
            }
        }
    }
}

@Test(
    "A selection that goes on after a line break in a short cell fills the column"
)
func selectionsFillTheirColumnAfterLineBreaks() throws {
    for alignment in [":--", ":-:", "--:"] {
        let sample = TableSample(
            "| Heading | Heading |\n|\(alignment)|\(alignment)|\n| i<br>word | ו<br>שלום |"
        )
        let (columns, rows) = try sample.layouts()
        let rects = rows[1].selectionRects(in: 0..<rows[1].textLength).map(\.rect)
        try #require(rects.count == 4)
        let right = columns.textEdge(ofColumn: 0) + columns.widths[0]
        #expect(abs(rects[0].maxX - right) < 0.01, "\(alignment)")
        #expect(abs(rects[2].minX - columns.textEdge(ofColumn: 1)) < 0.01, "\(alignment)")
    }
}

@Test(
    "A selection that ends where a line wraps ends at the text"
)
func selectionsEndWhereALineWraps() throws {
    let sample = TableSample("| i Extraordinary |\n|---|", width: 130)
    let (columns, rows) = try sample.layouts()
    try #require(rows[0].start(ofLine: 1) == 2)
    let middle = columns.textEdge(ofColumn: 0) + columns.widths[0] / 2
    let wrapped = rows[0].selectionRects(in: 0..<2).map(\.rect)
    #expect(wrapped.count == 1 && wrapped[0].maxX < middle)
    let longer = rows[0].selectionRects(in: 0..<3).map(\.rect)
    #expect(longer.count == 2 && longer[0].maxX > middle)
}

@Test(
    "A link stays inside its column and names its place in the row"
)
func linksStayInTheirColumn() throws {
    let spaces = String(repeating: "&#x20;", count: 8)
    let sample = TableSample(
        """
        | [hello\(spaces)Extraordinary](https://example.com/a) | [b](https://example.com/b) |
        |--:|---|
        """,
        width: 200
    )
    let (columns, rows) = try sample.layouts()
    let links = rows[0].links
    try #require(links.count == 2 && links[0].frames.count > 1)
    let end = columns.textEdge(ofColumn: 0) + columns.widths[0]
    #expect(links[0].frames.allSatisfy { $0.maxX <= end + 0.01 })
    let text = rows[0].text as NSString
    #expect(links.map { text.substring(with: NSRange($0.range)) } == links.map(\.text))
}

@MainActor
@Test(
    "Spaces at the end of a line keep their background and their caret in the column",
    arguments: [
        (cell: "`x     `<br>wide word", alignment: "--:", caret: 6),
        (cell: "`x     `<br>wide word", alignment: ":-:", caret: 6),
        (cell: "`hello         Extraordinary`", alignment: "--:", caret: 13),
        (cell: "`hello          `<br>wide word", alignment: ":-:", caret: 10),
        (cell: "`שלום     `<br>wide word", alignment: "---", caret: 9),
        (cell: "`שלום hello   `<br>wide word", alignment: ":-:", caret: 13),
    ]
)
func spacesStayInTheirColumn(
    sample: (cell: String, alignment: String, caret: Int)
) throws {
    let table = TableSample(
        "| A | B |\n|\(sample.alignment)|---|\n| \(sample.cell) | b |",
        width: 190
    )
    let (columns, texts) = try table.texts()
    let text = texts[1]
    let row = text.layout
    let left = columns.textEdge(ofColumn: 0)
    let right = left + columns.widths[0]
    let column = left - 0.01...right + 0.01
    let caret = text.caretRect(at: sample.caret).minX
    #expect(column.contains(caret), "The caret stands at \(caret), not in \(column).")
    let point = CGPoint(x: caret, y: row.lines[0].bounds.midY)
    let closest = try #require(text.caret(closestTo: point))
    let found = text.caretRect(at: closest.offset, isUpstream: closest.isUpstream)
    #expect(abs(found.minX - caret) < 0.01)
    let frames = row.rectangles(lines: 0..<1, scale: 2).filter { $0.kind == .background }
        .map(\.frame)
    #expect(!frames.isEmpty)
    #expect(frames.allSatisfy { column.contains($0.minX) && column.contains($0.maxX) })
    let ink = InkCanvas(width: row.contentWidth, height: row.height) { context in
        let padding = TableSample.padding
        context.clip(
            to: CGRect(
                x: left - padding.left + 2,
                y: padding.top,
                width: columns.widths[0] + padding.left + padding.right - 4,
                height: row.height
            )
        )
        row.draw(lines: 0..<1, in: context, for: .standard)
    }
    let bounds = try #require(ink.inkBounds)
    #expect(bounds.minX > left - 1 && bounds.maxX < right + 1, "The row draws at \(bounds).")
}

@MainActor
@Test(
    "A touch at the edge of a column finds the end of the line that it is on"
)
func touchesAtAnEdgeStayOnTheirLine() throws {
    let word = String(repeating: "A", count: 21)
    let table = TableSample(
        "| A | B |\n|--:|---|\n| \(word) | b |",
        width: 165
    )
    let (columns, texts) = try table.texts()
    let row = texts[1].layout
    let edge = columns.textEdge(ofColumn: 0) + columns.widths[0]
    let wrappedLines = 0..<row.lines.count - 2
    #expect(!wrappedLines.isEmpty)
    for line in wrappedLines {
        let touch = CGPoint(x: edge, y: row.lines[line].bounds.midY)
        #expect(texts[1].offset(closestTo: touch) == row.start(ofLine: line + 1))
    }
}

@Test(
    "Spaces after a letter that leans out of its column leave the letter whole"
)
func spacesLeaveALeaningLetterWhole() throws {
    let table = TableSample(
        "| A | B |\n|--:|---|\n| *`W`* | |\n| *`W     `* | |"
    )
    let (columns, rows) = try table.layouts()
    let end = columns.textEdge(ofColumn: 0) + columns.widths[0]
    let ink = rows[1...].map { row in
        InkCanvas(width: row.contentWidth, height: row.height) { context in
            context.clip(to: CGRect(x: end, y: 2, width: 8, height: row.height))
            row.draw(lines: 0..<1, in: context, for: .standard)
        }
    }
    #expect(ink[0].inkBounds != nil)
    #expect(ink[0] == ink[1])
}

@Test(
    "Parts of a row draw what the whole row draws, also ink that leaves its line and spaces of code"
)
func partsOfARowDrawTheWholeRow() throws {
    let letters = Array(repeating: "Ǻ", count: 24).joined(separator: "<br>")
    var table = TableSample("| A | B |\n|---|--:|\n| \(letters) | `b          ` |")
    table.style.body.font = try #require(UIFont(name: "AvenirNext-Regular", size: 17))
    let row = try table.layouts().rows[1]
    let whole = InkCanvas(width: row.contentWidth, height: row.height) { context in
        row.draw(lines: row.lines.indices, in: context, for: .standard)
    }
    let bounds = CGRect(x: 0, y: 0, width: row.contentWidth, height: row.height)
    for (width, height) in [(bounds.width, 16), (16, bounds.height)] {
        let parts = InkCanvas(width: bounds.width, height: bounds.height) { context in
            for x in stride(from: 0, to: bounds.width, by: width) {
                for y in stride(from: 0, to: bounds.height, by: height) {
                    context.saveGState()
                    context.clip(to: CGRect(x: x, y: y, width: width, height: height))
                    row.draw(lines: row.lines.indices, in: context, for: .standard)
                    context.restoreGState()
                }
            }
        }
        #expect(parts == whole)
    }
}

@Test(
    "The background of a line does not cover an accent that rises from the line below"
)
func accentsDrawOverTheBackgroundAbove() throws {
    var table = TableSample(
        "| A | B |\n|--:|---|\n| `W`<br>`Ǻ     ` | |"
    )
    let font: UIFont = try #require(UIFont(name: "AvenirNext-Regular", size: 36))
    table.style.codeSpan.font = font
    let (columns, rows) = try table.layouts()
    let row = rows[1]
    let column = CGRect(
        x: columns.textEdge(ofColumn: 0),
        y: 2,
        width: columns.widths[0],
        height: row.height - 4
    )
    func canvas(drawing parts: [Range<Int>]) -> InkCanvas {
        InkCanvas(width: row.contentWidth, height: row.height) { context in
            context.clip(to: column)
            for lines in parts {
                row.draw(lines: lines, in: context, for: .standard)
            }
        }
    }
    #expect(canvas(drawing: [0..<2]) == canvas(drawing: [0..<1, 1..<2]))
}

@Test("The widest word of a header cell counts on any of its lines")
func widestHeaderWordCountsOnAnyLine() throws {
    let word = "Donaudampfschifffahrtsgesellschaften"
    let header = String(repeating: "数字列", count: 60)
    let widths = try ["\(word) 1", "\(header)<br>\(word) 1", header].map { cell in
        let sample = TableSample("| \(cell) | \(sentence) |\n|---|---|")
        return try #require(sample.layouts().columns.widths.first)
    }
    #expect(widths[1] == widths[0])
    #expect(widths[2] < widths[0])
}

@Test(
    "A word is as wide as its parts when other text lies between them"
)
func wordOfBothDirectionsIsNarrow() throws {
    let word = "Donaudampfschifffahrtsgesellschaft:שלום"
    let sample = TableSample("| \(word) | \(word) חברים יקרים |\n|---|---|")
    let widths = try sample.layouts().columns.widths
    #expect(abs(widths[0] - widths[1]) <= 8)
}

@Test("The lines of a cell follow the alignment of its column")
func cellsAlign() throws {
    let thai = Array(repeating: "สวัสดี\u{200B}", count: 12).joined()
    let sample = TableSample(
        """
        | \(sentence) | \(sentence) | \(sentence) |
        |:--|:-:|--:|
        | short | short | short |
        | a<br>bbbb | a<br>bbbb | a<br>bbbb |
        | \(thai) | \(thai) | \(thai) |
        """,
        width: 700
    )
    let (columns, rows) = try sample.layouts()
    for row in rows {
        for line in row.lines.indices {
            let end = line + 1 < row.lines.count ? row.start(ofLine: line + 1) : row.textLength
            var range = row.start(ofLine: line)..<end
            while let last = row.text.utf16.dropFirst(range.lowerBound).prefix(range.count).last,
                last == 0x20 || last == 0x09 || last == 0x2028
            {
                range = range.lowerBound..<range.upperBound - 1
            }
            let rects = row.selectionRects(in: range).map(\.rect)
            let ink = rects.dropFirst().reduce(try #require(rects.first)) { $0.union($1) }
            let column = columns.column(nearestTo: ink.midX, among: 3)
            let left = ink.minX - columns.textEdge(ofColumn: column)
            let right = columns.widths[column] - left - ink.width
            #expect(left > -0.01 && right > -0.01)
            switch column {
            case 0: #expect(abs(left) < 0.01, "\(line) of \(row.text)")
            case 1: #expect(abs(left - right) < 0.02, "\(line) of \(row.text)")
            default: #expect(abs(right) < 0.01, "\(line) of \(row.text)")
            }
        }
    }
    #expect(rows[2].lines.count == 6)
}

@Test(
    "The first column of a right-to-left table is the rightmost one"
)
func rightToLeftTableStartsAtTheRight() throws {
    let sample = TableSample(
        """
        | שם | מספר |
        |---|---|
        | תפוח | 12 |
        """
    )
    let (columns, rows) = try sample.layouts()
    for row in rows {
        let edges = row.lines.map(\.bounds.maxX)
        #expect(abs(edges[0] - (370 - 12)) < 1)
        #expect(edges[1] < columns.textEdge(ofColumn: 0) - 12)
        #expect(abs(edges[1] - columns.textEdge(ofColumn: 1) - columns.widths[1]) < 0.01)
    }
}

@Test(
    "Only a br tag breaks a line in a cell",
    arguments: [
        ("a<br>b", "a\u{2028}b"), ("a<BR/>b", "a\u{2028}b"), ("a<Br \t/>b", "a\u{2028}b"),
        ("a**b<br>c**", "ab\u{2028}c"), ("a`<br>`b", "a<br>b"), ("a<hr>b", "a<hr>b"),
        ("a<b r>b", "a<b r>b"), ("a<br>", "a"), ("a<br>**b<br>**<br/>", "a\u{2028}b"),
    ]
)
func breakTagsBreakLines(cell: String, text: String) throws {
    let sample = TableSample("| \(cell) |\n|---|")
    let row = try #require(sample.layouts().rows.first)
    #expect(row.text == text)
    #expect(row.lines.count == text.split(separator: "\u{2028}").count)
}

@Test("A cell wraps exactly when its text is wider than its column")
func measuresTellWhenACellWraps() throws {
    for size in TextSize.allCases {
        let sample = TableSample(
            """
            | Word | **\(sentence)** |
            |---|---|
            | Donaudampfschifffahrt | 你好，世界。`let value = 1` and שלום עולם |
            | *fiancé* 👩‍💻 | https://example.com/docs/a/long/path/index.html |
            """,
            size: size
        )
        var wide = sample
        wide.width = 9_000
        let texts = try wide.layouts().rows.map { row in row.lines.map(\.bounds.width) }
        let (columns, rows) = try sample.layouts()
        for (row, texts) in zip(rows, texts) {
            for (column, text) in texts.enumerated() {
                let edge = columns.textEdge(ofColumn: column)
                let cell = edge - 0.01..<edge + columns.widths[column] + 0.01
                let lines = row.lines.count { cell.contains($0.bounds.midX) }
                #expect((lines > 1) == (text > columns.widths[column]), "\(size) \(column)")
            }
        }
    }
}

@Test("The first lines of a row share a baseline")
func rowsKeepBaselinesAndHeights() throws {
    let sample = TableSample(
        "| Name | 名字 | `code` |\n|---|---|---|\n| a | \(sentence) | `b` |"
    )
    let (columns, rows) = try sample.layouts()
    for layout in rows {
        var baselines: [CGFloat] = []
        for column in 0..<3 {
            let edge = columns.textEdge(ofColumn: column)
            let lines = layout.lines.filter { $0.bounds.minX >= edge - 0.01 }
            baselines.append(try #require(lines.map(\.baseline).min()))
        }
        #expect(Set(baselines.map { ($0 * 100).rounded() }).count == 1)
    }
}

@MainActor
@Test("A row keeps the height it had when its text gets shorter while a document streams")
func rowKeepsItsHeight() async throws {
    let label = String(repeating: "docs ", count: 30) + "page"
    let table = "| Name | Link |\n|---|---|\n| a | [link][\(label)] |"
    let definition = "\n\n[\(label)]: https://example.com"
    let steps = try await streamedTable([table, table + definition])
    let rows = try TableSample(table + definition).layouts().rows
    try #require(steps.map(\.count) == [2, 2])
    #expect(steps[0][1].height > rows[1].height)
    #expect(steps[1][1].height == steps[0][1].height)
    #expect(steps[1][1].text == rows[1].text)
}

@MainActor
@Test("A table that grows keeps the widths that its earlier text gave the columns")
func growingTableKeepsItsMeasures() async throws {
    let table = "| Name | Link |\n|---|---|\n| one | two |\n| a | [link][docs page] |"
    let definition = "\n\n[docs page]: https://example.com"
    let steps = try await streamedTable([table, table + definition])
    let earlier = try #require(steps[0].first).columns.widths
    let grown = try #require(steps[1].first).columns.widths
    let direct = try TableSample(table + definition).layouts().columns.widths
    #expect(steps[1].map(\.text) != steps[0].map(\.text))
    #expect(grown == earlier)
    #expect(direct[0] == grown[0])
    #expect(direct[1] < grown[1])
}

@MainActor
@Test("A layout from the top leaves a table with too much to measure to a later one")
func tableWithTooMuchToMeasureWaits() {
    let header =
        "|" + String(repeating: "a|", count: 10) + "\n|"
        + String(repeating: "-|", count: 10) + "\n"
    let tables = [
        ("few cells", String(repeating: "|x|\n", count: 20), true),
        ("many cells", String(repeating: "|x|\n", count: 30), false),
        ("a long row", "| \(String(repeating: "word ", count: 500))|", false),
    ]
    for (name, rows, fits) in tables {
        let layout = TableSample(header + rows).makeWaitingLayout()
        layout.synchronousBudget = .seconds(60)
        DocumentLayout.sharedFirstLayoutDeadline = nil
        layout.layoutFromTop()
        DocumentLayout.sharedFirstLayoutDeadline = nil
        #expect((layout.firstFragment != nil) == fits, "\(name)")
    }
}

@Test("A row that the core could not lay out answers ranges and heights")
func rowWithoutLines() throws {
    let sample = TableSample("| A | B |\n|---|---|")
    let row = TableRowLayout(
        block: CoreBlockLayout(emptyWithWidth: sample.width),
        columns: try sample.layouts().columns,
        style: sample.style.table,
        isHeader: true,
        height: 20
    )
    #expect(row.height == 20)
    #expect(row.selectionRects(in: 0..<1).isEmpty)
    #expect(row.lineIndices(drawingIn: 0..<20, placedAt: 0).isEmpty)
}

@Test("Every cell of a table with many columns keeps to its column")
func manyColumnsKeepTheirText() throws {
    let cells = String(repeating: "word|", count: 20)
    let sample = TableSample(
        "|\(cells)\n|\(String(repeating: "-|", count: 20))"
    )
    let (columns, rows) = try sample.layouts()
    let row = try #require(rows.first)
    #expect(row.lines.count >= 20)
    for line in row.lines {
        let column = columns.column(nearestTo: line.bounds.midX, among: 20)
        let left = columns.textEdge(ofColumn: column)
        #expect(line.bounds.maxX <= left + columns.widths[column] + 1)
    }
}

@MainActor
@Test(
    "An estimate of the columns counts the longest text of rows that do not show"
)
func estimateCountsLongestText() throws {
    let rows = (0..<200).map { row in
        let domain = row == 150 ? "the-longest-name-of-all.example.com" : "example.com"
        return "| \(domain) | \(sentence) \(row) | \(sentence) |"
    }
    let markdown = (["| Domain | Notes | More |", "| --- | --- | --- |"] + rows)
        .joined(separator: "\n")
    let sample = TableSample(markdown)
    #expect(try sample.estimatedColumns(showing: 20) == sample.layouts().columns)
}

@MainActor
@Test("An estimate leaves room in a column whose only text it did not compare")
func estimateKeepsEmptyColumnsOpen() throws {
    let rows = (0..<2_100).map { "| \($0) | \($0 == 2_090 ? "Hail" : "") | Dry |" }
    let markdown = (["| No | | Rain |", "| --- | --- | --- |"] + rows).joined(separator: "\n")
    let sample = TableSample(markdown)
    let columns = try sample.estimatedColumns(showing: 20)
    let em = TextSize.standard.style.tableText.font.pointSize
    #expect(columns.widths.allSatisfy { $0 >= em })
}
