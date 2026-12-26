import CRorkMarkdown

/// The records of some units of one block, with each list, item and quote once.
///
/// A block can be laid out in several units, and a card splits the lists and quotes around it, so
/// each unit repeats the containers that it lies in. Joining the units puts the records of all of
/// them into one tree again.
struct JoinedRecords: Sendable {
    /// The records in document order.
    ///
    /// The source of a container goes from its start in the first unit that holds it to its end in
    /// the last one.
    private(set) var records: [UnitRecord] = []

    /// The positions of the first records in the containers that start above the units, by the
    /// index of the container.
    private var firstPositions: [Int: Int] = [:]

    /// The containers that the last record lies in, outermost first, with the index of each in the
    /// block and in ``records``.
    private var openContainers: [(record: Int, index: Int)] = []

    /// The units, each with the index in ``records`` of the first record that came with it.
    private var units: [(first: Int, unit: LayoutUnit)] = []

    /// Adds the next unit of the same block.
    ///
    /// The records of the unit go into the containers that it shares with the units above.
    ///
    /// - Parameter unit: The unit.
    /// - Returns: The index in ``records`` of each record of the unit, starting with the records
    ///   around a card.
    @discardableResult
    mutating func append(_ unit: LayoutUnit) -> [Int] {
        let containers = unit.containers
        let unitRecords = unit.cardContainers + unit.records
        let shared = zip(openContainers, containers).prefix { $0.record == Int($1.record) }.count
        openContainers.removeSubrange(shared...)
        let sharedIndexes = openContainers.map(\.index)
        for (depth, index) in sharedIndexes.enumerated() {
            records[index].size += unitRecords[depth].size - UInt32(shared - depth)
            records[index].end = unitRecords[depth].end
        }
        let firstNew = records.count
        units.append((firstNew, unit))
        for (offset, container) in containers[shared...].enumerated() {
            firstPositions[firstNew + offset] = Int(container.position)
            openContainers.append((Int(container.record), firstNew + offset))
        }
        records += unitRecords[shared...]
        openContainers.removeAll { $0.index + Int(records[$0.index].size) < records.count }
        openLastContainers(
            from: firstNew + containers.count - shared,
            startingAt: unit.firstRecord
        )
        return sharedIndexes + Array(firstNew..<records.count)
    }

    /// Finds the lists, items and quotes that the last record lies in and that a later unit can go
    /// on with.
    ///
    /// A record can count more records than the unit holds, because a card splits it. This counts
    /// those only when their unit comes.
    ///
    /// - Parameters:
    ///   - first: The index in ``records`` of the first record of the last unit's own.
    ///   - record: The index of that record in the block.
    private mutating func openLastContainers(from first: Int, startingAt record: Int) {
        var index = first
        while index < records.count {
            let next = index + records[index].step
            guard next >= records.count else {
                index = next
                continue
            }
            records[index].size = UInt32(records.count - index)
            guard [.list, .item, .quote].contains(records[index].kind) else {
                return
            }
            openContainers.append((record + index - first, index))
            index += 1
        }
    }

    /// Returns the indexes of the children of a record.
    func children(of index: Int) -> [Int] {
        let end = min(records.count, index + Int(records[index].size))
        var children: [Int] = []
        var child = index + 1
        while child < end {
            children.append(child)
            child += records[child].step
        }
        return children
    }

    /// Returns the unit that a record came with, which holds its text and its strings.
    func unit(of index: Int) -> LayoutUnit {
        units[units.partitioningIndex { $0.first > index } - 1].unit
    }

    /// Returns the number of an item of an ordered list.
    ///
    /// - Parameters:
    ///   - position: The position of the item among the children of the list in ``records``.
    ///   - list: The index of the list.
    /// - Returns: The number that the reply shows, also when the list starts above the units.
    func number(ofItemAt position: Int, in list: Int) -> Int {
        Int(records[list].values[0]) + firstPositions[list, default: 0] + position
    }

    /// Returns whether an item starts in the units, and not above them.
    ///
    /// The units show no marker for an item that starts above them.
    func hasMarker(_ item: Int) -> Bool {
        firstPositions[item] == nil
    }
}
