import CRorkMarkdown
import Foundation
import Testing
import UIKit

@testable import RorkMarkdown

/// Lays out the rows of a table as a document does.
private struct TableSample {
    let elements: TextElements
    var style: LayoutStyle
    let width: CGFloat

    static let padding = BlockPadding(top: 6, left: 12, bottom: 6, right: 12)

    init(
        _ markdown: String,
        size: TextSize = .standard,
        width: CGFloat = 370
    ) throws {
        elements = TestDocument(markdown: markdown).parts[0]
        var style = size.style
        style.table.cellPadding = Self.padding
        self.style = style
        self.width = width
    }

    func row(_ index: Int) throws -> TableRow {
        let element = try #require(elements.sharedElements(from: index, to: index + 1).first)
        return TableRow(element: element, style: CoreLayoutStyle(style))
    }

    func table(
        after earlier: MeasuredTable? = nil,
        in availableWidth: AvailableTableWidth? = nil
    ) throws -> TableLayout {
        try #require(
            TableLayout(
                elements: elements.sharedElements(from: 0, to: .max),
                earlier: earlier,
                availableWidth: availableWidth ?? AvailableTableWidth(width: width),
                style: CoreLayoutStyle(style)
            )
        )
    }

    func estimate(showing shown: [Int]) -> TableLayout? {
        TableLayout(
            elements: elements.sharedElements(from: 0, to: .max),
            earlier: nil,
            availableWidth: AvailableTableWidth(width: width),
            style: CoreLayoutStyle(style),
            showing: shown,
            maximumRowLength: 2_048
        )
    }

    func layouts() throws -> (columns: TableColumns, rows: [TableRowLayout]) {
        let table = try table()
        return (table.measured.columns, (0..<elements.count).map { table.row($0) })
    }
}

/// Returns columns without padding that lie side by side.
private func columns(widths: [CGFloat]) -> TableColumns {
    var end: CGFloat = 0
    let edges = widths.map { width in
        defer { end += width }
        return end
    }
    return TableColumns(
        widths: widths,
        padding: .zero,
        isRightToLeft: false,
        extent: 0..<end,
        scrolls: false,
        textEdges: edges
    )
}

private let sentence = "A long sentence that needs more than one line in every column of a phone"

@Test("A caret and a selection stay in the column of their cell")
func rowPlacesOffsetsInColumns() throws {
    let sample = try TableSample(
        """
        | Name | Notes | Last |
        |---|:-:|--:|
        | one | \(sentence) | 12 |
        | שלום עולם וכל מי שגר בו ועוד | שלום עולם וכל מי שגר בו ועוד מילים | one two |
        |  | [link](https://example.com) and `code` | שלום |
        """,
        width: 700
    )
    let (columns, rows) = try sample.layouts()
    #expect(rows.map(\.text)[3] == "\tlink and code\tשלום")
    for row in rows {
        let ends = row.text.utf16.enumerated().filter { $0.element == 0x09 }.map(\.offset)
        for offset in 0...row.textLength {
            let column = ends.count { $0 < offset }
            let left = columns.textEdge(ofColumn: column) - TableSample.padding.left
            let right = left + columns.widths[column] + 24
            let caret = row.caretRect(at: offset)
            #expect((left...right).contains(caret.midX), "\(offset) in \(row.text)")
            let isBoundary =
                offset == row.textLength
                || row.characterRange(containing: offset).lowerBound == offset
            if isBoundary {
                let point = CGPoint(x: caret.midX, y: caret.midY)
                let found = row.caretRect(at: row.offset(closestTo: point))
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
        let sample = try TableSample(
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
        let sample = try TableSample(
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
    let sample = try TableSample("| i Extraordinary |\n|---|", width: 130)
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
    let sample = try TableSample(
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
    let table = try TableSample(
        "| A | B |\n|\(sample.alignment)|---|\n| \(sample.cell) | b |",
        width: 190
    )
    let (columns, rows) = try table.layouts()
    let row = rows[1]
    let left = columns.textEdge(ofColumn: 0)
    let right = left + columns.widths[0]
    let column = left - 0.01...right + 0.01
    let caret = row.caretRect(at: sample.caret).midX
    #expect(column.contains(caret), "The caret stands at \(caret), not in \(column).")
    let found = row.offset(closestTo: CGPoint(x: caret, y: row.lines[0].bounds.midY))
    #expect(abs(row.caretRect(at: found).midX - caret) < 0.01)
    #expect(row.offset(closestTo: caret, onLine: 0) == found)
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

@Test(
    "A touch at the edge of a column finds the end of the line that it is on"
)
func touchesAtAnEdgeStayOnTheirLine() throws {
    let word = String(repeating: "A", count: 21)
    let table = try TableSample(
        "| A | B |\n|--:|---|\n| \(word) | b |",
        width: 165
    )
    let (columns, rows) = try table.layouts()
    let row = rows[1]
    let edge = columns.textEdge(ofColumn: 0) + columns.widths[0]
    let wrappedLines = 0..<row.lines.count - 2
    #expect(!wrappedLines.isEmpty)
    for line in wrappedLines {
        let touch = CGPoint(x: edge, y: row.lines[line].bounds.midY)
        #expect(row.offset(closestTo: touch) == row.start(ofLine: line + 1))
    }
}

@Test(
    "Spaces after a letter that leans out of its column leave the letter whole"
)
func spacesLeaveALeaningLetterWhole() throws {
    let table = try TableSample(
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
    var table = try TableSample("| A | B |\n|---|--:|\n| \(letters) | `b          ` |")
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
    var table = try TableSample(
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
    let header = String(repeating: "数字列", count: 60)
    let sample = try TableSample("| \(header)<br>Donau 1 |\n|---|")
    let cell = try #require(sample.table().measured.cells(ofRow: 0).first)
    let layout = try sample.row(0).layout(in: columns(widths: [CGFloat(cell.text)]), cells: [cell])
    let word = try #require(layout.text.range(of: "Donau"))
    let rects = layout.selectionRects(in: try #require(Range(NSRange(word, in: layout.text))))
    #expect(CGFloat(cell.word) == rects.first?.rect.width.rounded(.up))
}

@Test(
    "A word is as wide as its parts when other text lies between them"
)
func wordOfBothDirectionsIsNarrow() throws {
    let sample = try TableSample("| USD:שלום | USD:שלום חברים יקרים |\n|---|---|")
    let cells = try sample.table().measured.cells(ofRow: 0)
    #expect(abs(cells[0].word - cells[1].word) <= 1)
    #expect(cells[1].word < cells[1].text)
}

@Test("The lines of a cell follow the alignment of its column")
func cellsAlign() throws {
    let thai = Array(repeating: "สวัสดี\u{200B}", count: 12).joined()
    let sample = try TableSample(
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
    let sample = try TableSample(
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
    let sample = try TableSample("| \(cell) |\n|---|")
    let row = try #require(sample.layouts().rows.first)
    #expect(row.text == text)
    #expect(row.lines.count == text.split(separator: "\u{2028}").count)
}

@Test("A cell wraps exactly when its text is wider than its column")
func measuresTellWhenACellWraps() throws {
    for size in TextSize.allCases {
        let sample = try TableSample(
            """
            | Word | **\(sentence)** |
            |---|---|
            | Donaudampfschifffahrt | 你好，世界。`let value = 1` and שלום עולם |
            | *fiancé* 👩‍💻 | https://example.com/docs/a/long/path/index.html |
            """,
            size: size
        )
        let table = try sample.table().measured
        for index in 0..<sample.elements.count {
            let row = try sample.row(index)
            let cells = table.cells(ofRow: index)
            for column in cells.indices {
                for (extra, wraps) in [(CGFloat(0), false), (-3, true)] {
                    let widths = cells.indices.map {
                        $0 == column ? CGFloat(cells[column].text) + extra : 9_000
                    }
                    let lines = row.layout(in: columns(widths: widths), cells: cells).lines.count
                    #expect((lines > cells.count) == wraps, "\(size) \(index) \(column)")
                }
            }
        }
    }
}

@Test("The first lines of a row share a baseline, and a row keeps the height it had")
func rowsKeepBaselinesAndHeights() throws {
    let sample = try TableSample(
        "| Name | 名字 | `code` |\n|---|---|---|\n| a | \(sentence) | `b` |"
    )
    let table = try sample.table()
    let columns = table.measured.columns
    for row in 0..<sample.elements.count {
        let layout = table.row(row)
        var baselines: [CGFloat] = []
        for column in 0..<3 {
            let edge = columns.textEdge(ofColumn: column)
            let lines = layout.lines.filter { $0.bounds.minX >= edge - 0.01 }
            baselines.append(try #require(lines.map(\.baseline).min()))
        }
        #expect(Set(baselines.map { ($0 * 100).rounded() }).count == 1)
        #expect(table.row(row, minimumHeight: 200).height == 200)
        #expect(table.row(row, minimumHeight: 1).height == layout.height)
    }
}

@Test("A table that grows keeps the widths of its unchanged rows and of the earlier text of others")
func growingTableKeepsItsMeasures() throws {
    let header = "| Name | Link |\n|---|---|\n| one | two |\n"
    let row = "| a | [link](https://example.com/docs) |"
    var earlier = try TableSample(header + row.dropLast(3)).table().measured
    earlier.discardRows(from: 2)
    let sample = try TableSample(header + row)
    let mirrored = AvailableTableWidth(left: 0, right: sample.width, isFilledFromRight: true)
    let moved = try sample.table(after: earlier, in: mirrored).measured
    let link = { (table: MeasuredTable) in table.cells(ofRow: 2).last?.text ?? 0 }
    #expect(link(moved) == link(earlier))
    let grown = try sample.table(after: earlier).measured
    let direct = try sample.table().measured
    for row in 0..<2 {
        let words = [grown, direct].map { $0.cells(ofRow: row).map(\.word) }
        #expect(words[0] == words[1])
    }
    #expect(link(grown) == link(earlier))
    #expect(link(direct) < link(grown))
}

@Test("A layout in a frame leaves a table with too much to measure to a later one")
func tableWithTooMuchToMeasureWaits() throws {
    let header =
        "|" + String(repeating: "a|", count: 10) + "\n|"
        + String(repeating: "-|", count: 10) + "\n"
    let tables = [
        ("few cells", String(repeating: "|x|\n", count: 20), true),
        ("many cells", String(repeating: "|x|\n", count: 30), false),
        ("a long row", "| \(String(repeating: "word ", count: 500))|", false),
    ]
    for (name, rows, fits) in tables {
        let sample = try TableSample(header + rows)
        let table = TableLayout(
            elements: sample.elements.sharedElements(from: 0, to: .max),
            earlier: nil,
            availableWidth: AvailableTableWidth(width: sample.width),
            style: CoreLayoutStyle(sample.style),
            maximumRowLength: 2_048
        )
        #expect((table != nil) == fits, "\(name)")
    }
}

@Test("A row that the core could not lay out answers points and offsets")
func rowWithoutLines() throws {
    let sample = try TableSample("| A | B |\n|---|---|")
    let row = TableRowLayout(
        block: CoreBlockLayout(emptyWithWidth: sample.width),
        columns: try sample.table().measured.columns,
        style: sample.style.table,
        isHeader: true,
        minimumHeight: 20
    )
    #expect(row.height == 20)
    #expect(row.offset(closestTo: CGPoint(x: 100, y: 10)) == 0)
    #expect(row.caretRect(at: 0).minX.isFinite)
    #expect(row.characterRange(at: CGPoint(x: 100, y: 10)) == nil)
    #expect(row.selectionRects(in: 0..<1).isEmpty)
    #expect(row.lineIndices(drawingIn: 0..<20, placedAt: 0).isEmpty)
}

@Test("Every cell of a table with many columns keeps to its column")
func manyColumnsKeepTheirText() throws {
    let cells = String(repeating: "word|", count: 20)
    let sample = try TableSample(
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
    let sample = try TableSample(markdown)
    let estimate = try #require(sample.estimate(showing: Array(0..<20)))
    #expect(!estimate.fitsEveryRow)
    #expect(estimate.measured.columns == (try sample.table().measured.columns))
}

@Test("An estimate leaves room in a column whose only text it did not compare")
func estimateKeepsEmptyColumnsOpen() throws {
    let rows = (0..<2_100).map { "| \($0) | \($0 == 2_090 ? "Hail" : "") | Dry |" }
    let markdown = (["| No | | Rain |", "| --- | --- | --- |"] + rows).joined(separator: "\n")
    let sample = try TableSample(markdown)
    let estimate = try #require(sample.estimate(showing: Array(0..<20)))
    let em = TextSize.standard.style.tableText.font.pointSize
    #expect(estimate.measured.columns.widths.allSatisfy { $0 >= em })
}
