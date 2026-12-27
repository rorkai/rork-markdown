import CoreText
import Synchronization
package import UIKit

/// The fonts that formulas take beside text in the fonts of one layout style.
///
/// The fonts stay picked for as long as the style lives, because every paragraph with a formula
/// needs them again.
package final class FormulaFonts: Equatable, Sendable {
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

    /// The system's math font, or `nil` when the system has none.
    ///
    /// The first use creates it, and a use on another thread meanwhile waits until it is there.
    private static let systemMathFont = UIFont(name: "STIXTwoMath-Regular", size: 17)

    private let picked = Mutex<[SharedFont: Faces?]>([:])
    private let isPrepared = Atomic(false)

    /// Creates an empty set of fonts.
    package init() {}

    /// Returns whether both are one set of fonts, which a style and its copies share.
    package static func == (first: FormulaFonts, second: FormulaFonts) -> Bool {
        first === second
    }

    /// Starts to pick the fonts of formulas beside text in a font off the main thread, unless an
    /// earlier call did.
    ///
    /// Creating the math font took 0.6 ms on an iPhone 17 Pro, and 4.6 ms in the first launch after
    /// the app was installed (2026-12-20). A formula that a view lays out on the main thread before
    /// the font is there waits for the rest of that time.
    ///
    /// - Parameters:
    ///   - font: The font of the text around the formulas.
    ///   - faces: The faces of the style that the text is in.
    package func prepare(beside font: UIFont, of faces: FontFaces) {
        guard !isPrepared.exchange(true, ordering: .relaxed) else {
            return
        }
        Task.detached(priority: .userInitiated) {
            _ = self.faces(beside: font, of: faces)
        }
    }

    /// Picks the fonts of formulas beside text in a font.
    ///
    /// The math font takes the size that makes its lowercase x as tall as that of the text.
    ///
    /// - Parameters:
    ///   - font: The font of the text around the formulas.
    ///   - faces: The faces of the style that the text is in.
    /// - Returns: The fonts, or `nil` when the system has no math font.
    package func faces(beside font: UIFont, of faces: FontFaces) -> Faces? {
        let key = SharedFont(font)
        if let found = picked.withLock({ $0[key] }) {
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
        picked.withLock { $0[key] = .some(math) }
        return math
    }

    private static func mathFont(beside font: UIFont) -> UIFont? {
        guard let math = systemMathFont?.withSize(font.pointSize), math.xHeight > 0,
            font.xHeight > 0
        else {
            return systemMathFont?.withSize(font.pointSize)
        }
        return math.withSize(font.pointSize * font.xHeight / math.xHeight)
    }
}
