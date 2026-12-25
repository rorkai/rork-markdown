import Foundation
import Testing
import UIKit

@testable import RorkMarkdown

/// Lays out the rows of a table as a reply does, with TextKit 2 or with the core.
private struct TableSample {
    let units: LayoutUnits
    var style: LayoutStyle
    let engine: TextEngine
    let width: CGFloat

    static let padding = BlockPadding(top: 6, left: 12, bottom: 6, right: 12)

    init(
        _ markdown: String,
        engine: TextEngine,
        size: TextSize = .standard,
        width: CGFloat = 370
    ) throws {
        let parser = try CoreParser()
        var consumer = PatchConsumer()
        consumer.append(markdown)
        for case .patch(let bytes) in [try parser.append(markdown[...]), try parser.finish()] {
            #expect(consumer.receive(bytes).outcome == .applied)
        }
        units = LayoutUnits(of: try #require(consumer.blocks.first), source: consumer.source)
        var style = size.style
        style.table.cellPadding = Self.padding
        self.style = style
        self.engine = engine
        self.width = width
    }

    func layOut(
        _ block: PatchBlock,
        _ source: SourceSpan,
        _ width: CGFloat?
    ) -> any UnitLayout {
        if engine == .core, let fonts = CoreFontState.shared,
            let layout = try? CoreBlockLayout(
                block: block,
                source: source,
                style: style,
                width: width ?? 0,
                fonts: fonts,
                wrapsLines: width != nil
            )
        {
            return layout
        }
        return BlockLayout(
            block: block,
            source: source,
            style: style,
            width: width ?? 0,
            wrapsLines: width != nil
        )
    }

    func table(
        after earlier: MeasuredTable? = nil,
        in room: TableRoom? = nil
    ) throws -> TableLayout {
        try #require(
            TableLayout(
                units: units.sharedUnits(from: 0, to: .max),
                earlier: earlier,
                room: room ?? TableRoom(width: width),
                style: style,
                layOut: layOut
            )
        )
    }

    func estimate(showing shown: [Int]) -> TableLayout? {
        TableLayout(
            units: units.sharedUnits(from: 0, to: .max),
            earlier: nil,
            room: TableRoom(width: width),
            style: style,
            showing: shown,
            maximumRowLength: 2_048,
            layOut: layOut
        )
    }

    func layouts() throws -> (columns: TableColumns, rows: [TableRowLayout]) {
        let table = try table()
        return (table.measured.columns, (0..<units.count).map { table.row($0) })
    }
}

private let sentence = "A long sentence that needs more than one line in every column of a phone"

@Test("A caret and a selection stay in the column of their cell", arguments: TextEngine.allCases)
func rowPlacesOffsetsInColumns(engine: TextEngine) throws {
    let sample = try TableSample(
        """
        | Name | Notes | Last |
        |---|:-:|--:|
        | one | \(sentence) | 12 |
        | שלום עולם וכל מי שגר בו ועוד | שלום עולם וכל מי שגר בו ועוד מילים | one two |
        |  | [link](https://example.com) and `code` | שלום |
        """,
        engine: engine,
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
    "A selection that goes on after a line reaches the side of its column",
    arguments: TextEngine.allCases
)
func selectionsFillTheirColumn(engine: TextEngine) throws {
    let hebrew = "שלום עולם וכל מי שגר בו ועוד מילים רבות שממשיכות לשורה הבאה"
    for alignment in [":--", ":-:", "--:"] {
        let sample = try TableSample(
            "| \(sentence) | \(hebrew) |\n|\(alignment)|\(alignment)|",
            engine: engine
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
    "A selection that goes on after a line break in a short cell fills the column",
    arguments: TextEngine.allCases
)
func selectionsFillTheirColumnAfterLineBreaks(engine: TextEngine) throws {
    for alignment in [":--", ":-:", "--:"] {
        let sample = try TableSample(
            "| Heading | Heading |\n|\(alignment)|\(alignment)|\n| i<br>word | ו<br>שלום |",
            engine: engine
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
    "A selection that ends where a line wraps ends at the text",
    arguments: TextEngine.allCases
)
func selectionsEndWhereALineWraps(engine: TextEngine) throws {
    let sample = try TableSample("| i Extraordinary |\n|---|", engine: engine, width: 130)
    let (columns, rows) = try sample.layouts()
    try #require(rows[0].start(ofLine: 1) == 2)
    let middle = columns.textEdge(ofColumn: 0) + columns.widths[0] / 2
    let wrapped = rows[0].selectionRects(in: 0..<2).map(\.rect)
    #expect(wrapped.count == 1 && wrapped[0].maxX < middle)
    let longer = rows[0].selectionRects(in: 0..<3).map(\.rect)
    #expect(longer.count == 2 && longer[0].maxX > middle)
}

@Test(
    "A link stays inside its column and names its place in the row",
    arguments: TextEngine.allCases
)
func linksStayInTheirColumn(engine: TextEngine) throws {
    let spaces = String(repeating: "&#x20;", count: 8)
    let sample = try TableSample(
        """
        | [hello\(spaces)Extraordinary](https://example.com/a) | [b](https://example.com/b) |
        |--:|---|
        """,
        engine: engine,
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
    arguments: TextEngine.allCases,
    [
        (cell: "`x     `<br>wide word", alignment: "--:", caret: 6),
        (cell: "`x     `<br>wide word", alignment: ":-:", caret: 6),
        (cell: "`hello         Extraordinary`", alignment: "--:", caret: 13),
        (cell: "`hello          `<br>wide word", alignment: ":-:", caret: 10),
        (cell: "`שלום     `<br>wide word", alignment: "---", caret: 9),
        (cell: "`שלום hello   `<br>wide word", alignment: ":-:", caret: 13),
    ]
)
func spacesStayInTheirColumn(
    engine: TextEngine,
    sample: (cell: String, alignment: String, caret: Int)
) throws {
    let table = try TableSample(
        "| A | B |\n|\(sample.alignment)|---|\n| \(sample.cell) | b |",
        engine: engine,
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
    "A touch at the edge of a column finds the end of the line that it is on",
    arguments: TextEngine.allCases
)
func touchesAtAnEdgeStayOnTheirLine(engine: TextEngine) throws {
    let word = String(repeating: "A", count: 21)
    let table = try TableSample(
        "| A | B |\n|--:|---|\n| \(word) | b |",
        engine: engine,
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
    "Spaces after a letter that leans out of its column leave the letter whole",
    arguments: TextEngine.allCases
)
func spacesLeaveALeaningLetterWhole(engine: TextEngine) throws {
    let table = try TableSample(
        "| A | B |\n|--:|---|\n| *`W`* | |\n| *`W     `* | |",
        engine: engine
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
    "Parts of a tall row draw what the whole row draws, also ink that leaves its line",
    arguments: TextEngine.allCases
)
func partsOfARowDrawTheWholeRow(engine: TextEngine) throws {
    let letters = Array(repeating: "Ǻ", count: 24).joined(separator: "<br>")
    var table = try TableSample("| A | B |\n|---|--:|\n| \(letters) | b |", engine: engine)
    table.style.body.font = try #require(UIFont(name: "AvenirNext-Regular", size: 17))
    let row = try table.layouts().rows[1]
    let whole = InkCanvas(width: row.contentWidth, height: row.height) { context in
        row.draw(lines: row.lines.indices, in: context, for: .standard)
    }
    let parts = InkCanvas(width: row.contentWidth, height: row.height) { context in
        for top in stride(from: 0, to: row.height, by: 16) {
            context.saveGState()
            context.clip(to: CGRect(x: 0, y: top, width: row.contentWidth, height: 16))
            row.draw(lines: row.lines.indices, in: context, for: .standard)
            context.restoreGState()
        }
    }
    #expect(parts == whole)
}

@Test(
    "The background of a line does not cover an accent that rises from the line below",
    arguments: TextEngine.allCases
)
func accentsDrawOverTheBackgroundAbove(engine: TextEngine) throws {
    var table = try TableSample(
        "| A | B |\n|--:|---|\n| `W`<br>`Ǻ     ` | |",
        engine: engine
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

@Test("Measuring a header cell reads each of its lines from the core once")
func headerWordsReadTheirLineOnce() throws {
    let header = String(repeating: "数字列", count: 60)
    let sample = try TableSample("| \(header)<br>Donau 1 |\n|---|", engine: .core)
    let unit = try #require(sample.units.sharedUnits(from: 0, to: .max).first)
    var layouts: [any UnitLayout] = []
    var row = TableRow(unit: unit) { block, source, width in
        let layout = sample.layOut(block, source, width)
        layouts.append(layout)
        return layout
    }
    let measures = row.measure()
    let layout = try #require(layouts.first as? CoreBlockLayout)
    #expect(layout.clusterReadCount == 2)
    let word = try #require(layout.text.range(of: "Donau"))
    let rects = layout.selectionRects(in: try #require(Range(NSRange(word, in: layout.text))))
    #expect(measures.cells[0].word == rects.first?.rect.width.rounded(.up))
}

@Test(
    "A word is as wide as its parts when other text lies between them",
    arguments: TextEngine.allCases
)
func wordOfBothDirectionsIsNarrow(engine: TextEngine) throws {
    let sample = try TableSample("| USD:שלום | USD:שלום חברים יקרים |\n|---|---|", engine: engine)
    let unit = try #require(sample.units.sharedUnits(from: 0, to: .max).first)
    var row = TableRow(unit: unit, layOut: sample.layOut)
    let cells = row.measure().cells
    #expect(abs(cells[0].word - cells[1].word) <= 1)
    #expect(cells[1].word < cells[1].text)
}

@Test("The lines of a cell follow the alignment of its column", arguments: TextEngine.allCases)
func cellsAlign(engine: TextEngine) throws {
    let thai = Array(repeating: "สวัสดี\u{200B}", count: 12).joined()
    let sample = try TableSample(
        """
        | \(sentence) | \(sentence) | \(sentence) |
        |:--|:-:|--:|
        | short | short | short |
        | a<br>bbbb | a<br>bbbb | a<br>bbbb |
        | \(thai) | \(thai) | \(thai) |
        """,
        engine: engine,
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
    "The first column of a right-to-left table is the rightmost one",
    arguments: TextEngine.allCases
)
func rightToLeftTableStartsAtTheRight(engine: TextEngine) throws {
    let sample = try TableSample(
        """
        | שם | מספר |
        |---|---|
        | תפוח | 12 |
        """,
        engine: engine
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
    let sample = try TableSample("| \(cell) |\n|---|", engine: .textKit)
    let row = try #require(sample.layouts().rows.first)
    #expect(row.text == text)
    #expect(row.lines.count == text.split(separator: "\u{2028}").count)
}

@Test("A cell wraps exactly when its text is wider than its column", arguments: TextEngine.allCases)
func measuresTellWhenACellWraps(engine: TextEngine) throws {
    for size in TextSize.allCases {
        let sample = try TableSample(
            """
            | Word | **\(sentence)** |
            |---|---|
            | Donaudampfschifffahrt | 你好，世界。`let value = 1` and שלום עולם |
            | *fiancé* 👩‍💻 | https://example.com/docs/a/long/path/index.html |
            """,
            engine: engine,
            size: size
        )
        for index in 0..<sample.units.count {
            var row = TableRow(unit: sample.units[index], layOut: sample.layOut)
            let rowMeasures = row.measure()
            for (column, measures) in rowMeasures.cells.enumerated() {
                for (extra, wraps) in [(CGFloat(0), false), (-3, true)] {
                    let widths = rowMeasures.cells.indices.map {
                        $0 == column ? measures.text + extra : 9_000
                    }
                    let columns = TableColumns(
                        widths: widths,
                        padding: .zero,
                        isRightToLeft: false,
                        room: TableRoom(width: 370)
                    )
                    let lines = row.layout(
                        in: columns,
                        measures: rowMeasures,
                        style: sample.style.table
                    ).lines.count
                    #expect(
                        (lines > rowMeasures.cells.count) == wraps,
                        "\(size) \(index) \(column)"
                    )
                }
            }
        }
    }
}

@Test("The first lines of a row share a baseline, and a row keeps the height it had")
func rowsKeepBaselinesAndHeights() throws {
    let sample = try TableSample(
        "| Name | 名字 | `code` |\n|---|---|---|\n| a | \(sentence) | `b` |",
        engine: .textKit
    )
    let table = try sample.table()
    let columns = table.measured.columns
    for row in 0..<sample.units.count {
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
    let link = "| a | [link](https://example.com/docs) |"
    var earlier = try TableSample(header + link.dropLast(3), engine: .textKit).table().measured
    earlier.discardRows(from: 2)
    let sample = try TableSample(header + link, engine: .textKit)
    let mirrored = TableRoom(left: 0, right: sample.width, isFilledFromRight: true)
    let moved = try sample.table(after: earlier, in: mirrored).measured
    #expect(moved.rows[2].cells[1].text == earlier.rows[2].cells[1].text)
    let grown = try sample.table(after: earlier).measured
    let direct = try sample.table().measured
    #expect(grown.rows.prefix(2) == direct.rows.prefix(2))
    #expect(grown.rows[2].cells[1].text == earlier.rows[2].cells[1].text)
    #expect(direct.rows[2].cells[1].text < grown.rows[2].cells[1].text)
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
        let sample = try TableSample(header + rows, engine: .core)
        let table = TableLayout(
            units: sample.units.sharedUnits(from: 0, to: .max),
            earlier: nil,
            room: TableRoom(width: sample.width),
            style: sample.style,
            maximumRowLength: 2_048,
            layOut: sample.layOut
        )
        #expect((table != nil) == fits, "\(name)")
    }
}

@Test("A row answers points and offsets beside a cell that the core could not lay out")
func rowWithACellWithoutLines() throws {
    let sample = try TableSample("| A | B |\n|---|---|\n| refused | c |", engine: .core)
    let table = try #require(
        TableLayout(
            units: sample.units.sharedUnits(from: 0, to: .max),
            earlier: nil,
            room: TableRoom(width: sample.width),
            style: sample.style
        ) { block, source, width in
            let layout = sample.layOut(block, source, width)
            return layout.text == "refused"
                ? CoreBlockLayout(emptyWithWidth: width ?? 0, style: sample.style) : layout
        }
    )
    let row = table.row(1)
    #expect(row.text == "\tc")
    for x in stride(from: 0, to: sample.width, by: 10) {
        let offset = row.offset(closestTo: CGPoint(x: x, y: row.height / 2))
        #expect((0...2).contains(offset))
        #expect(row.caretRect(at: offset).minX.isFinite)
    }
    #expect(row.selectionRects(in: 0..<2).count == 1)
}

@Test("Every cell of a table with many columns keeps to its column", arguments: TextEngine.allCases)
func manyColumnsKeepTheirText(engine: TextEngine) throws {
    let cells = String(repeating: "word|", count: 20)
    let sample = try TableSample(
        "|\(cells)\n|\(String(repeating: "-|", count: 20))",
        engine: engine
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
    "An estimate of the columns counts the longest text of rows that do not show",
    arguments: TextEngine.allCases
)
func estimateCountsLongestText(engine: TextEngine) throws {
    let rows = (0..<200).map { row in
        let domain = row == 150 ? "the-longest-name-of-all.example.com" : "example.com"
        return "| \(domain) | \(sentence) \(row) | \(sentence) |"
    }
    let markdown = (["| Domain | Notes | More |", "| --- | --- | --- |"] + rows)
        .joined(separator: "\n")
    let sample = try TableSample(markdown, engine: engine)
    let estimate = try #require(sample.estimate(showing: Array(0..<20)))
    #expect(!estimate.fitsEveryRow)
    #expect(estimate.measured.columns == (try sample.table().measured.columns))
}

@Test("An estimate leaves room in a column whose only text it did not compare")
func estimateKeepsEmptyColumnsOpen() throws {
    let rows = (0..<2_100).map { "| \($0) | \($0 == 2_090 ? "Hail" : "") | Dry |" }
    let markdown = (["| No | | Rain |", "| --- | --- | --- |"] + rows).joined(separator: "\n")
    let sample = try TableSample(markdown, engine: .core)
    let estimate = try #require(sample.estimate(showing: Array(0..<20)))
    let em = TextSize.standard.style.tableText.font.pointSize
    #expect(estimate.measured.columns.widths.allSatisfy { $0 >= em })
}
