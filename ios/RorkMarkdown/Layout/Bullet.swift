package import UIKit

/// The shape of a bullet, which follows the level of its list.
///
/// All shapes cover the same area, so that no level of a list looks heavier than another.
package enum Bullet: CaseIterable, Hashable, Sendable {
    case disc
    case circle
    case square

    /// Creates the bullet of a list at a level, where the shapes repeat after three levels.
    ///
    /// - Parameter level: The level of the list, which is 1 for a list in no other list.
    package init(level: Int) {
        self = Self.allCases[max(0, level - 1) % Self.allCases.count]
    }

    /// The character that the text holds for the bullet.
    package var character: String {
        switch self {
        case .disc: "\u{2022}"
        case .circle: "\u{25E6}"
        case .square: "\u{25AA}\u{FE0E}"
        }
    }

    /// The width of the shape as a multiple of the disc's.
    ///
    /// A circle is a tenth wider than the disc, as that of the system font is, which gives its line
    /// room for the disc's area around the hole.
    package var relativeWidth: CGFloat {
        switch self {
        case .disc: 1
        case .circle: 1.1
        case .square: CGFloat.pi.squareRoot() / 2
        }
    }

    /// The part of a circle's area that its line covers.
    package static var circleCoverage: CGFloat {
        1 / (Bullet.circle.relativeWidth * Bullet.circle.relativeWidth)
    }

    /// Returns where the shape lies, from the origin of the bullet's character on the baseline with
    /// the y axis pointing up.
    ///
    /// Without a size, the shape has the center of the font's own bullet. With one, it starts at the
    /// origin, as a task's box starts where its tab does.
    ///
    /// - Parameters:
    ///   - size: The width of a disc in points, or `nil` for that of the font's own bullet.
    ///   - disc: Where the font of the marker draws its own bullet, as ``discBounds(in:)`` gives it.
    /// - Returns: The bounds of the shape, in points.
    package func bounds(size: CGFloat?, disc: CGRect) -> CGRect {
        let width = (size ?? max(disc.width, disc.height)) * relativeWidth
        return CGRect(
            x: size == nil ? disc.midX - width / 2 : 0,
            y: disc.midY - width / 2,
            width: width,
            height: width
        )
    }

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
        let disc = Bullet.disc.character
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
