import CoreText
import Synchronization
package import UIKit

/// The fonts that formulas take beside text in the fonts of one layout style.
///
/// The fonts stay picked for as long as the style lives, because every paragraph with a formula
/// needs them again.
package final class FormulaFonts: Sendable {
    /// The fonts that a formula typesets in.
    package struct Faces: Sendable {
        /// The font of the formula's symbols, a font with a `MATH` table.
        package var math: UIFont

        /// The font of `\text`, which is that of the text around the formula.
        package var regular: UIFont
        package var bold: UIFont
        package var italic: UIFont
        package var boldItalic: UIFont
        package var sansSerif: UIFont
        package var monospaced: UIFont
    }

    /// The PostScript name of the system's math font.
    private static let mathFontName = "STIXTwoMath-Regular"

    private let picked = Mutex<[UIFont: Faces?]>([:])

    /// Creates an empty set of fonts.
    package init() {}

    /// Picks the fonts of formulas beside text in a font.
    ///
    /// The math font takes the size that makes its lowercase x as tall as that of the text.
    ///
    /// - Parameters:
    ///   - font: The font of the text around the formulas.
    ///   - faces: The faces of the style that the text is in.
    /// - Returns: The fonts, or `nil` when the system has no math font.
    package func faces(beside font: UIFont, of faces: FontFaces) -> Faces? {
        if let found = picked.withLock({ $0[font] }) {
            return found
        }
        let math = Self.mathFont(beside: font).map { math in
            Faces(
                math: math,
                regular: font,
                bold: faces.face(of: font, isBold: true, isItalic: false),
                italic: faces.face(of: font, isBold: false, isItalic: true),
                boldItalic: faces.face(of: font, isBold: true, isItalic: true),
                sansSerif: .systemFont(ofSize: font.pointSize),
                monospaced: .monospacedSystemFont(ofSize: font.pointSize, weight: .regular)
            )
        }
        picked.withLock { $0[font] = .some(math) }
        return math
    }

    private static func mathFont(beside font: UIFont) -> UIFont? {
        guard let math = UIFont(name: mathFontName, size: font.pointSize), math.xHeight > 0,
            font.xHeight > 0
        else {
            return UIFont(name: mathFontName, size: font.pointSize)
        }
        return math.withSize(font.pointSize * font.xHeight / math.xHeight)
    }
}
