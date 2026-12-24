import RorkMarkdown
import Testing

private func list(_ count: Int, isOrdered: Bool) -> TestDocument {
    TestDocument([
        .list(
            TestList(
                isOrdered: isOrdered,
                items: (1...count).map { (nil, [.paragraph([.text("Item \($0)")])]) }
            )
        )
    ])
}

/// Updates the units of a document's first block to those of another and returns the first unit
/// that changed, after checking that the result matches units built from the new block whole.
private func firstChangedUnit(
    from old: TestDocument,
    to new: TestDocument,
    fromRecord record: Int
) throws -> Int {
    let oldBlock = try #require(old.blocks.first)
    let newBlock = try #require(new.blocks.first)
    var units = LayoutUnits(of: oldBlock, source: old.source)
    let first = units.update(to: newBlock, source: new.source, fromRecord: record)
    #expect(sameUnits(units, LayoutUnits(of: newBlock, source: new.source)))
    return first
}

/// Returns whether two sets of units hold the same records and source and cover the same
/// children.
private func sameUnits(_ first: LayoutUnits, _ second: LayoutUnits) -> Bool {
    first.count == second.count
        && (0..<first.count).allSatisfy { unit in
            first[unit].block == second[unit].block && first[unit].source == second[unit].source
                && first[unit].children?.positions == second[unit].children?.positions
                && first[unit].children?.firstRecord == second[unit].children?.firstRecord
        }
}

@Test("A change inside a list item builds the units again from the item that holds it")
func changeInsideListStartsAtItsItem() throws {
    let before = list(12, isOrdered: false)
    let after = list(13, isOrdered: false)
    let block = try #require(before.blocks.first)
    let sixthItem = try #require(
        block.records.indices.filter { block.records[$0].kind == .item }.dropFirst(5).first
    )
    #expect(try firstChangedUnit(from: before, to: after, fromRecord: sixthItem + 2) == 5)
    #expect(try firstChangedUnit(from: before, to: after, fromRecord: block.records.count) == 11)
    #expect(try firstChangedUnit(from: before, to: after, fromRecord: 0) == 0)
}

@Test(
    "A change at the start of a list item also builds the item before it, because it can grow it"
)
func changeAtAnItemStartRebuildsTheItemBefore() throws {
    let before = TestDocument([
        .list(
            TestList(items: [
                (nil, [.paragraph([.text("First")])]),
                (nil, [.paragraph([.text("Second")])]),
            ])
        )
    ])
    let after = TestDocument([
        .list(
            TestList(items: [
                (nil, [.paragraph([.text("First")]), .paragraph([.text("Added")])]),
                (nil, [.paragraph([.text("Second")])]),
            ])
        )
    ])
    let block = try #require(before.blocks.first)
    let secondItem = try #require(
        block.records.indices.filter { block.records[$0].kind == .item }.dropFirst().first
    )
    #expect(try firstChangedUnit(from: before, to: after, fromRecord: secondItem) == 0)
}

@Test(
    "A list item that loses its last records is built again, though the next item now starts there"
)
func removalAtTheEndOfAnItemStartsAtThatItem() throws {
    let before = TestDocument([
        .list(
            TestList(items: [
                (nil, [.paragraph([.text("First "), .strong([.text("bold")])])]),
                (nil, [.paragraph([.text("Second")])]),
            ])
        )
    ])
    let after = TestDocument([
        .list(
            TestList(items: [
                (nil, [.paragraph([.text("First ")])]),
                (nil, [.paragraph([.text("Second")])]),
            ])
        )
    ])
    let old = try #require(before.blocks.first)
    let new = try #require(after.blocks.first)
    let changed = try #require(
        new.records.indices.first { new.records[$0].kind != old.records[$0].kind }
    )
    #expect(try firstChangedUnit(from: before, to: after, fromRecord: changed) == 0)
}

@Test("A numbered list builds every item again when its largest number gets a third digit")
func widerNumbersRestartTheList() throws {
    func firstChangedUnit(whenItemsFollow count: Int) throws -> Int {
        let before = list(count, isOrdered: true)
        let records = try #require(before.blocks.first).records.count
        let after = list(count + 1, isOrdered: true)
        return try RorkMarkdownTests.firstChangedUnit(from: before, to: after, fromRecord: records)
    }
    #expect(try firstChangedUnit(whenItemsFollow: 9) == 8)
    #expect(try firstChangedUnit(whenItemsFollow: 10) == 9)
    #expect(try firstChangedUnit(whenItemsFollow: 99) == 0)
}

@Test("A code block splits into runs of 32 whole lines when a line has more than one segment")
func codeSplitsIntoRunsOfWholeLines() throws {
    let document = TestDocument([.code(info: "", lines: (1...40).map { "line \($0)" })])
    let original = try #require(document.blocks.first)
    var records = [original.records[0]]
    for segment in original.records.dropFirst() {
        var head = segment
        head.end = segment.start + 1
        var tail = segment
        tail.start = segment.start + 1
        records += [head, tail]
    }
    records[0].size = UInt32(records.count)
    let units = LayoutUnits(of: PatchBlock(id: 1, records: records), source: document.source)
    #expect(units.count == 2)
    #expect(units[0].children?.positions == 0..<64)
    #expect(units[1].children?.positions == 64..<80)
}

@Test("Units updated after each step of a streamed reply match units built from each block whole")
func streamedUpdatesMatchWholeUnits() throws {
    let item: (Int) -> (Bool?, [TestBlock]) = { number in
        (
            nil,
            [
                .paragraph([.text("Item \(number) with "), .strong([.text("bold")])]),
                .code(info: "", lines: (0..<(number % 3)).map { "line \($0)" }),
            ]
        )
    }
    let document = TestDocument([
        .paragraph([.text("Before the list.")]),
        .list(TestList(isOrdered: true, start: 7, items: (1...6).map(item))),
        .code(info: "swift", lines: (1...70).map { "let value\($0) = \($0)" }),
        .table((1...12).map { row in [[.text("Row \(row)")], [.code("cell")]] }),
        .list(TestList(isLoose: true, items: (1...4).map(item))),
    ])
    var stream = StreamedDocument(document)
    var units: [UInt64: LayoutUnits] = [:]
    while !stream.isComplete {
        let changes = stream.reveal(upTo: stream.length + 5)
        let source = stream.source
        for block in stream.blocks {
            guard let record = changes.changedBlocks[block.id] else {
                continue
            }
            if units[block.id] == nil {
                units[block.id] = LayoutUnits(of: block, source: source)
            } else {
                _ = units[block.id]?.update(to: block, source: source, fromRecord: record)
            }
            let updated = try #require(units[block.id])
            #expect(
                sameUnits(updated, LayoutUnits(of: block, source: source)),
                "Block \(block.id) differs after \(stream.length) code units."
            )
        }
    }
}
