import CoreGraphics

extension CGFloat {
    /// The longest length in points that a style keeps, which is more than a thousand screens.
    ///
    /// The heights of a document add up many lengths, and all of them stay finite with this one.
    static let longestStyleLength: CGFloat = 1_000_000

    /// Returns the length that a style keeps for one that the app set.
    ///
    /// Apps often compute a length, and the result can be infinite or not a number. The layout takes
    /// neither, and Core Animation raises an exception for a layer at such a place.
    ///
    /// - Parameters:
    ///   - length: The length in points that the app set.
    ///   - shortest: The length for one that is shorter or not a number.
    /// - Returns: A length from `shortest` to ``longestStyleLength``.
    static func styleLength(_ length: CGFloat, atLeast shortest: CGFloat = 0) -> CGFloat {
        length > shortest ? Swift.min(length, longestStyleLength) : shortest
    }
}
