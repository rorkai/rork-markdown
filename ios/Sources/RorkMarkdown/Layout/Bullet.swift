import CRorkMarkdown
package import UIKit

/// The shape of a bullet, which follows the level of its list.
///
/// All shapes cover the same area, so that no level of a list looks heavier than another.
package enum Bullet: CaseIterable, Hashable, Sendable {
    case disc
    case circle
    case square

    /// Creates the bullet that a marker of the core draws, or `nil` for the box of a task.
    init?(_ kind: RmdListMarkerKind) {
        switch kind {
        case RMD_LIST_MARKER_DISC: self = .disc
        case RMD_LIST_MARKER_CIRCLE: self = .circle
        case RMD_LIST_MARKER_SQUARE: self = .square
        default: return nil
        }
    }

    /// The part of a circle's area that its line covers.
    ///
    /// The circle is a tenth wider than the disc, which gives its line room for the disc's area
    /// around the hole.
    package static let circleCoverage: CGFloat = 1 / (1.1 * 1.1)

    /// Returns where a font draws its bullet character, from the character's origin on the
    /// baseline with the y axis pointing up.
    ///
    /// `UITextView` draws the disc of an `NSTextList` as this character on iOS 27.2 (2026-12-23),
    /// so a disc of this size looks as in the system's lists. A font without the character takes
    /// the place from the font that draws it instead.
    ///
    /// - Parameter font: The font of the marker.
    /// - Returns: The bounds of the character's ink, in points.
    package static func discBounds(in font: UIFont) -> CGRect {
        let disc = "\u{2022}"
        let font = CTFontCreateForString(
            font as CTFont,
            disc as CFString,
            CFRange(location: 0, length: disc.utf16.count)
        )
        var characters = Array(disc.utf16)
        var glyph = CGGlyph(0)
        CTFontGetGlyphsForCharacters(font, &characters, &glyph, 1)
        return CTFontGetBoundingRectsForGlyphs(font, .default, &glyph, nil, 1)
    }
}
