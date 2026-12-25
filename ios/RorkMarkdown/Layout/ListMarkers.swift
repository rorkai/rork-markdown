import Synchronization
package import UIKit

/// The widths of the markers that size the gutters of lists in a layout style's fonts.
///
/// The gutter of a list fits the widest number of ``minimumDigits`` digits, and that of an ordered
/// list also the widest with as many digits as its last number. So the gutter changes only when the
/// last number gains or loses a digit past them. The items that a streamed list adds line up with
/// the items before them, which keep their layout until that happens. The widths stay with the
/// style, because a reply lays out each of its units apart and finding a marker lays out a line of
/// text. The style outlives a reply, so the set keeps the markers of at most ``capacity`` fonts and
/// forgets them all when it reaches that number.
package final class ListMarkers: Equatable, Sendable {
    private struct Key: Hashable, Sendable {
        var font: UIFont
        var delimiter: String
        var isMeasuredByCore: Bool
    }

    private struct Markers: Sendable {
        var numbers: [String]
        var widths: [CGFloat?]
    }

    /// The most fonts that a set keeps the markers of, counting each delimiter apart.
    package static let capacity = 64

    /// The fewest digits that a list keeps room for.
    ///
    /// It does so from its first item, so its text stays in place when the tenth item streams in.
    package static let minimumDigits = 2

    /// The most digits that a marker is found for.
    ///
    /// Markdown starts a list at a number of at most 9 digits, so a list that starts at
    /// 999,999,999 reaches 10 digits with its second item.
    package static let maximumDigits = 10

    /// The most widths that a set keeps of single markers, counting each font apart.
    private static let widthCapacity = 512

    private struct WidthKey: Hashable, Sendable {
        var font: UIFont
        var marker: String
        var isMeasuredByCore: Bool
    }

    private let markers = Mutex<[Key: Markers]>([:])
    private let markerWidths = Mutex<[WidthKey: CGFloat]>([:])
    private let discs = Mutex<[UIFont: CGRect]>([:])

    /// Creates an empty set of markers.
    package init() {}

    /// Returns whether both are one set of markers, which a style and its copies share.
    package static func == (first: ListMarkers, second: ListMarkers) -> Bool {
        first === second
    }

    /// Returns the width of the widest marker with a number of digits.
    ///
    /// The widest marker is the number followed by the delimiter that lays out widest among the
    /// numbers of that many digits, where only a number of one digit starts with 0. The width of
    /// a number adds up how far each of its digits moves the next, which depends on the kerning
    /// between the two, so `positions` lays out each pair of digits and each digit before the
    /// delimiter once. When `positions` places no glyph where a digit starts, as in a font that
    /// joins two digits into one glyph, the widest marker is the widest of the numbers that
    /// repeat one digit.
    ///
    /// A font that changes the shape of a digit by the digits around it can make another number
    /// wider, so in such a font the width is no upper bound. On the iOS 27.2 simulator
    /// (2026-12-21), Zapfino at 17 points made `20.` 0.51 points wider than `44.`, and `400000.`
    /// 3.6 points wider than the number of six digits found.
    ///
    /// - Parameters:
    ///   - digits: The number of digits. More than ``maximumDigits`` count as ``maximumDigits``.
    ///   - delimiter: The text that follows each number, such as `.` or `)`.
    ///   - font: The font that the markers draw in.
    ///   - isMeasuredByCore: Whether `positions` lays out text with the core, which keeps the
    ///     markers that the core finds apart from those that Core Text finds.
    ///   - positions: Lays out a text of ASCII characters on one line in `font`, and returns for
    ///     each character the distance in points from the line's start to its glyph, or `nil`
    ///     where no glyph starts, with the line's width.
    /// - Returns: The width in points that `positions` gives the widest marker, such as `80.`.
    package func widestWidth(
        digits: Int,
        delimiter: String,
        in font: UIFont,
        isMeasuredByCore: Bool,
        positions: (String) -> (positions: [CGFloat?], width: CGFloat)
    ) -> CGFloat {
        let key = Key(font: font, delimiter: delimiter, isMeasuredByCore: isMeasuredByCore)
        let index = min(max(digits, 1), Self.maximumDigits) - 1
        let found = markers.withLock { $0[key] }
        if let widest = found?.widths[index] {
            return widest
        }
        let numbers =
            found?.numbers
            ?? Self.widestNumbers(delimiter: delimiter, positions: positions)
            ?? Self.repeatedDigitNumbers(delimiter: delimiter, positions: positions)
        let widest = positions(numbers[index] + delimiter).width
        markers.withLock { markers in
            if markers[key] == nil, markers.count >= Self.capacity {
                markers = [:]
            }
            let empty = [CGFloat?](repeating: nil, count: Self.maximumDigits)
            markers[key, default: Markers(numbers: numbers, widths: empty)].widths[index] = widest
        }
        return widest
    }

    /// Returns where a font draws its own bullet, which the set keeps for each font.
    ///
    /// - Parameter font: The font of the marker.
    /// - Returns: The bounds that ``Bullet/discBounds(in:)`` gives.
    package func discBounds(in font: UIFont) -> CGRect {
        discs.withLock { discs in
            if let disc = discs[font] {
                return disc
            }
            if discs.count >= Self.capacity {
                discs = [:]
            }
            let disc = Bullet.discBounds(in: font)
            discs[font] = disc
            return disc
        }
    }

    /// Returns the width of a marker's characters, which the set keeps, because every layout of a
    /// list asks for it again.
    ///
    /// - Parameters:
    ///   - marker: The characters of the marker.
    ///   - font: The font of the item's text.
    ///   - isMeasuredByCore: Whether `measure` lays out text with the core.
    ///   - measure: Returns the width of the characters in the font that markers have beside text in
    ///     `font`.
    /// - Returns: The width in points.
    package func width(
        of marker: String,
        beside font: UIFont,
        isMeasuredByCore: Bool,
        measure: () -> CGFloat
    ) -> CGFloat {
        let key = WidthKey(font: font, marker: marker, isMeasuredByCore: isMeasuredByCore)
        if let width = markerWidths.withLock({ $0[key] }) {
            return width
        }
        let width = measure()
        markerWidths.withLock { widths in
            if widths.count >= Self.widthCapacity {
                widths = [:]
            }
            widths[key] = width
        }
        return width
    }

    /// Returns the widest number of each count of digits from 1 to ``maximumDigits``, or `nil`
    /// when `positions` places no glyph where a digit, or the space after a delimiter, starts.
    private static func widestNumbers(
        delimiter: String,
        positions: (String) -> (positions: [CGFloat?], width: CGFloat)
    ) -> [String]? {
        let pairs = (0..<100).map { String(format: "%02d ", $0) }.joined()
        let delimited = (0...9).map { "\($0)\(delimiter) " }.joined()
        let text = pairs + delimited
        let offsets = positions(text).positions
        guard offsets.count == text.utf16.count else {
            return nil
        }
        func distance(from start: Int, to end: Int) -> CGFloat? {
            guard let start = offsets[start], let end = offsets[end] else {
                return nil
            }
            return end - start
        }
        var steps = [[CGFloat]](repeating: [CGFloat](repeating: 0, count: 10), count: 10)
        for pair in 0..<100 {
            guard let step = distance(from: 3 * pair, to: 3 * pair + 1) else {
                return nil
            }
            steps[pair / 10][pair % 10] = step
        }
        var endings = [CGFloat](repeating: 0, count: 10)
        for digit in 0...9 {
            let start = pairs.utf16.count + digit * (delimiter.utf16.count + 2)
            guard let ending = distance(from: start, to: start + 1 + delimiter.utf16.count) else {
                return nil
            }
            endings[digit] = ending
        }
        var numbers = [String(widestIndex(count: 10) { endings[$0] })]
        var widest: [(width: CGFloat, number: String)] = (0...9).map { digit in
            digit == 0 ? (-.infinity, "") : (0, String(digit))
        }
        for _ in 2...maximumDigits {
            widest = (0...9).map { digit in
                let before = widestIndex(count: 10) { widest[$0].width + steps[$0][digit] }
                return (
                    widest[before].width + steps[before][digit],
                    widest[before].number + String(digit)
                )
            }
            let last = widestIndex(count: 10) { widest[$0].width + endings[$0] }
            numbers.append(widest[last].number)
        }
        return numbers
    }

    /// Returns, for each count of digits from 1 to ``maximumDigits``, the widest of the numbers
    /// that repeat one digit.
    private static func repeatedDigitNumbers(
        delimiter: String,
        positions: (String) -> (positions: [CGFloat?], width: CGFloat)
    ) -> [String] {
        (1...maximumDigits).map { count in
            let numbers = ((count == 1 ? 0 : 1)...9).map { digit in
                String(repeating: String(digit), count: count)
            }
            let widths = numbers.map { positions($0 + delimiter).width }
            return numbers[widestIndex(count: widths.count) { widths[$0] }]
        }
    }

    /// Returns the first index below `count` at which `width` is largest, or 0 when `count` is
    /// 0.
    private static func widestIndex(count: Int, width: (Int) -> CGFloat) -> Int {
        var widest = 0
        for index in 1..<max(count, 1) where width(index) > width(widest) {
            widest = index
        }
        return widest
    }
}
