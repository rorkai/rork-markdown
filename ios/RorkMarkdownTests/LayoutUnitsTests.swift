import RorkMarkdown
import Testing

private func units(ofList count: Int, isOrdered: Bool) throws -> (LayoutUnits, PatchBlock) {
    let document = TestDocument([
        .list(
            TestList(
                isOrdered: isOrdered,
                items: (1...count).map { (nil, [.paragraph([.text("Item \($0)")])]) }
            )
        )
    ])
    let block = try #require(document.blocks.first)
    return (LayoutUnits(of: block, source: SourceSpan(document.source)), block)
}

@Test("A change inside a list lays out again from the item that holds it")
func changeInsideListStartsAtItsItem() throws {
    let (before, _) = try units(ofList: 12, isOrdered: false)
    let (after, block) = try units(ofList: 13, isOrdered: false)
    let sixthItem = try #require(
        block.records.indices.filter { block.records[$0].kind == .item }.dropFirst(5).first
    )
    #expect(after.count == 13)
    #expect(after.firstChangedUnit(fromRecord: sixthItem, previous: before) == 5)
    #expect(after.firstChangedUnit(fromRecord: sixthItem + 2, previous: before) == 5)
    #expect(after.firstChangedUnit(fromRecord: block.records.count, previous: before) == 12)
    #expect(after.firstChangedUnit(fromRecord: 0, previous: before) == 0)
}

@Test(
    "A list item that loses its last records lays out again, though the next item now starts there"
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
    let oldUnits = LayoutUnits(of: old, source: SourceSpan(before.source))
    let newUnits = LayoutUnits(of: new, source: SourceSpan(after.source))
    #expect(newUnits.firstChangedUnit(fromRecord: changed, previous: oldUnits) == 0)
}

@Test("A numbered list lays out every item again when its largest number gains a digit")
func widerNumbersRestartTheList() throws {
    let (nine, _) = try units(ofList: 9, isOrdered: true)
    let (ten, tenItems) = try units(ofList: 10, isOrdered: true)
    let (eleven, elevenItems) = try units(ofList: 11, isOrdered: true)
    #expect(ten.firstChangedUnit(fromRecord: tenItems.records.count - 1, previous: nine) == 0)
    #expect(eleven.firstChangedUnit(fromRecord: elevenItems.records.count - 1, previous: ten) == 10)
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
    let units = LayoutUnits(
        of: PatchBlock(id: 1, records: records),
        source: SourceSpan(document.source)
    )
    #expect(units.count == 2)
    #expect(units.children(ofUnit: 0)?.positions == 0..<64)
    #expect(units.children(ofUnit: 1)?.positions == 64..<80)
}
