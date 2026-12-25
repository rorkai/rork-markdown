/// Some of the values that an object of the core holds, read in place.
///
/// The collection keeps the owner of the values, so they stay valid as long as it does.
struct CoreValues<Owner: AnyObject, Element>: RandomAccessCollection {
    private let owner: Owner
    private let base: UnsafePointer<Element>?
    let count: Int

    /// Wraps values that lie in the memory of an owner.
    ///
    /// - Parameters:
    ///   - owner: The object that frees the values when it goes.
    ///   - base: The first value, or `nil` without any.
    ///   - count: The number of values.
    init(owner: Owner, base: UnsafePointer<Element>?, count: Int) {
        self.owner = owner
        self.base = base
        self.count = base == nil ? 0 : count
    }

    var startIndex: Int { 0 }
    var endIndex: Int { count }

    subscript(position: Int) -> Element {
        precondition(position >= 0 && position < count)
        return withExtendedLifetime(owner) {
            UnsafeBufferPointer(start: base, count: count)[position]
        }
    }
}
