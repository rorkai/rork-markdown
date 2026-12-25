extension RandomAccessCollection where Index == Int {
    /// Returns the index of the first element for which a predicate holds, in a collection where
    /// the predicate is false for a prefix and true for the rest.
    func partitioningIndex(where belongsInSecondPartition: (Element) -> Bool) -> Int {
        var low = startIndex
        var high = endIndex
        while low < high {
            let middle = index(low, offsetBy: distance(from: low, to: high) / 2)
            if belongsInSecondPartition(self[middle]) {
                high = middle
            } else {
                low = index(after: middle)
            }
        }
        return low
    }
}

extension Array {
    /// Returns the element at an index, or `nil` if the index is outside the array.
    subscript(safe index: Int) -> Element? {
        indices.contains(index) ? self[index] : nil
    }
}
