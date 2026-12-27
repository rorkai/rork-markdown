package import UIKit

/// The distance between the baselines of consecutive lines that a text style asks for.
///
/// Each case asks for the distance that the case of the same name in SwiftUI's
/// `AttributedString.LineHeight` gives a `Text`, measured on iOS 26.5 and 27.2 (2026-12-11).
/// Unlike `Text`, a line is never shorter than the natural height of the fonts it holds, so the
/// glyphs of one line never reach into the next. The natural height leaves out the negative
/// leading that the system font has at the largest text sizes.
package enum LineHeightRule: Hashable, Sendable {
    /// The natural height of the fonts on each line.
    case natural

    /// A distance in points that stays the same at every text size.
    case exact(points: CGFloat)

    /// The font's point size times a factor.
    case multiple(factor: CGFloat)

    /// The font's point size plus a number of points.
    case leading(increase: CGFloat)

    /// Returns the distance in points between baselines that the rule asks for with a font, or
    /// `nil` when the rule asks for the natural height.
    ///
    /// The layout raises a smaller distance to the natural height of the line's fonts.
    func requestedDistance(for font: UIFont) -> CGFloat? {
        switch self {
        case .natural:
            nil
        case let .exact(points):
            points
        case let .multiple(factor):
            font.pointSize * factor
        case let .leading(increase):
            font.pointSize + increase
        }
    }
}

extension TextStyle {
    /// The distance in points between consecutive baselines.
    ///
    /// The distance is the one that the style asks for, but never less than the font's natural
    /// distance.
    var lineDistance: CGFloat {
        let natural = font.lineHeight + max(0, font.leading)
        return max(natural, lineHeight.requestedDistance(for: font) ?? natural)
    }
}
