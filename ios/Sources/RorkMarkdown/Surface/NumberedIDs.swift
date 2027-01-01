/// The ids of an app in their order with the numbers that the core knows them by.
///
/// An update usually changes a few ids among many. To compare two ids takes less time than to find one
/// in a dictionary, so the ids that are still the same at the start and at the end are only compared.
struct NumberedIDs {
    /// The ids in their order, each of them once.
    private(set) var ids: [AnyHashable] = []

    /// The numbers of the ids in the same order.
    private(set) var numbers: [UInt64] = []

    private var numbersByID: [AnyHashable: UInt64] = [:]

    /// What an update changed.
    struct Change {
        /// The place of each id before the update, or `nil` for a new one.
        var earlierPlaces: [Int?] = []

        /// The ids that are gone with their numbers.
        var gone: [AnyHashable: UInt64] = [:]
    }

    /// The descriptions of ids that came more than once in an update.
    struct Repeated: Error, CustomStringConvertible {
        let ids: [String]

        var description: String {
            ids.joined(separator: ", ")
        }
    }

    subscript(id: AnyHashable) -> UInt64? {
        numbersByID[id]
    }

    /// Takes other ids.
    ///
    /// - Parameters:
    ///   - newIDs: The ids in their new order.
    ///   - makeNumber: Returns the number of an id that was not there before.
    /// - Returns: What changed.
    /// - Throws: ``Repeated`` if an id comes more than once. Nothing changes then.
    mutating func update(
        to newIDs: [AnyHashable],
        makeNumber: (AnyHashable) -> UInt64
    ) throws(Repeated) -> Change {
        let start = zip(ids, newIDs).prefix { $0 == $1 }.count
        let rest = min(ids.count, newIDs.count) - start
        let end = zip(ids.reversed(), newIDs.reversed()).prefix(rest).prefix { $0 == $1 }.count
        var places: [AnyHashable: Int] = [:]
        for place in start..<ids.count - end {
            places[ids[place]] = place
        }
        let changed = newIDs[start..<newIDs.count - end]
        var seen = Set<AnyHashable>(minimumCapacity: changed.count)
        let repeated = changed.filter { id in
            !seen.insert(id).inserted || places[id] == nil && numbersByID[id] != nil
        }
        guard repeated.isEmpty else {
            throw Repeated(ids: repeated.map { String(reflecting: $0.base) })
        }
        var change = Change()
        change.earlierPlaces.reserveCapacity(newIDs.count)
        change.earlierPlaces.append(contentsOf: (0..<start).lazy.map { $0 })
        var newNumbers: [UInt64] = []
        newNumbers.reserveCapacity(changed.count)
        for id in changed {
            let place = places.removeValue(forKey: id)
            let number = place.map { numbers[$0] } ?? makeNumber(id)
            if place == nil {
                numbersByID[id] = number
            }
            newNumbers.append(number)
            change.earlierPlaces.append(place)
        }
        change.earlierPlaces.append(contentsOf: (ids.count - end..<ids.count).lazy.map { $0 })
        for (id, place) in places {
            change.gone[id] = numbers[place]
            numbersByID[id] = nil
        }
        numbers.replaceSubrange(start..<ids.count - end, with: newNumbers)
        ids = newIDs
        return change
    }
}
