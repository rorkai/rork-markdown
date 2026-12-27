import CoreText
import Synchronization
package import UIKit

/// The faces that strong and emphasized text take in the fonts of one layout style.
///
/// The faces stay picked for as long as the style lives, because a document can hold thousands of
/// strong runs and picking a face takes several microseconds.
package final class FontFaces: Equatable, Sendable {
    private let picked = Mutex<[FaceRequest: UIFont]>([:])
    private let monospacedDigits = Mutex<[SharedFont: UIFont]>([:])

    /// Creates an empty set of faces.
    package init() {}

    /// Returns whether both are one set of faces, which a style and its copies share.
    package static func == (first: FontFaces, second: FontFaces) -> Bool {
        first === second
    }

    /// Returns the face of a font that strong text, emphasized text or both take.
    ///
    /// Strong text takes the bold face of the font's family when that face is heavier than the
    /// font's own. Otherwise, as in a bold heading whose bold face is the heading's face, it
    /// takes a weight up to two steps heavier on the scale from ultralight to black. Emphasized
    /// text takes the family's italic face when that face keeps the weight, and otherwise the
    /// italic face of the font's weight. Text that is both takes the italic face of the strong
    /// face. A face keeps the font's width, design and feature settings.
    ///
    /// A face's weight comes from its position on the font's weight axis, because the
    /// descriptor of a text style's font reads as regular under Bold Text while the face it draws
    /// is semibold on iOS 26.5 (2026-12-14). A font without a weight axis, and a font for which
    /// no face of the right weight keeps the rest, takes the bold and italic faces of its family
    /// where it has them.
    ///
    /// - Parameters:
    ///   - font: The font of the text around the run.
    ///   - isBold: Whether the text is strong.
    ///   - isItalic: Whether the text is emphasized.
    /// - Returns: The face, or `font` when the text is neither strong nor emphasized.
    package func face(of font: UIFont, isBold: Bool, isItalic: Bool) -> UIFont {
        guard isBold || isItalic else {
            return font
        }
        let request = FaceRequest(font: font, isBold: isBold, isItalic: isItalic)
        if let face = picked.withLock({ $0[request] }) {
            return face
        }
        let face = request.pick()
        picked.withLock { $0[request] = face }
        return face
    }

    /// Returns a font whose digits all have one width, as the numbers of ordered lists take it.
    package func withMonospacedDigits(_ font: UIFont) -> UIFont {
        let key = SharedFont(font)
        return monospacedDigits.withLock { fonts in
            if let known = fonts[key] {
                return known
            }
            let descriptor = font.fontDescriptor.addingAttributes([
                .featureSettings: [
                    [
                        UIFontDescriptor.FeatureKey.type: kNumberSpacingType,
                        UIFontDescriptor.FeatureKey.selector: kMonospacedNumbersSelector,
                    ]
                ]
            ])
            let monospaced = UIFont(descriptor: descriptor, size: font.pointSize)
            fonts[key] = monospaced
            return monospaced
        }
    }
}

/// A font with the inline elements that change its face.
private struct FaceRequest: Hashable, Sendable {
    private let sharedFont: SharedFont
    private let isBold: Bool
    private let isItalic: Bool

    init(font: UIFont, isBold: Bool, isItalic: Bool) {
        sharedFont = SharedFont(font)
        self.isBold = isBold
        self.isItalic = isItalic
    }

    private var font: UIFont { sharedFont.font as UIFont }

    /// The tag of the weight axis of a variable font, `wght`.
    private static let weightAxis = NSNumber(value: 0x7767_6874)

    /// The tag of the width axis of a variable font.
    private static let widthAxis = NSNumber(value: 0x7764_7468)

    /// The position of each weight of the system font at its standard width on its weight axis,
    /// from ultralight to black.
    ///
    /// The monospaced and serif system fonts place each weight nearer to these than to any other
    /// weight, such as semibold at 571 and heavy at 810. Other widths of the system font place
    /// them elsewhere, such as semibold at 650 when condensed, so those use positions measured
    /// at their width.
    private static let standardPositions = positions(width: 0)

    /// The largest distance on the weight axis between two faces of one weight.
    ///
    /// The upright and italic faces of one weight lie up to 2 apart, and two neighboring weights
    /// of the system font lie at least 80 apart.
    private static let sameWeight = 20.0

    private static let systemFamily = UIFont.systemFont(ofSize: 17).familyName
    private static let monospacedFamily =
        UIFont.monospacedSystemFont(ofSize: 17, weight: .regular).familyName
    private static let serifFamily = family(of: .serif)
    private static let roundedFamily = family(of: .rounded)

    private static func family(of design: UIFontDescriptor.SystemDesign) -> String {
        let system = UIFont.systemFont(ofSize: 17).fontDescriptor
        return UIFont(descriptor: system.withDesign(design) ?? system, size: 17).familyName
    }

    private static func positions(width: Double) -> [Double] {
        LayoutStyle.weights.map {
            let font = UIFont.systemFont(ofSize: 17, weight: $0, width: UIFont.Width(width))
            return position(of: font) ?? 0
        }
    }

    /// Returns the position of a face on its font's weight axis, or `nil` for a font without one.
    ///
    /// The axes come from the font's attribute, because `CTFontCopyVariationAxes` also looks up
    /// the name of each axis and takes about a millisecond on iOS 27.2 (2026-12-14).
    private static func position(of font: UIFont) -> Double? {
        let variation = CTFontCopyVariation(font as CTFont) as? [NSNumber: NSNumber]
        if let value = variation?[weightAxis] {
            return value.doubleValue
        }
        let axes =
            CTFontCopyAttribute(font as CTFont, kCTFontVariationAxesAttribute)
            as? [[CFString: Any]] ?? []
        let axis = axes.first { ($0[kCTFontVariationAxisIdentifierKey] as? NSNumber) == weightAxis }
        return (axis?[kCTFontVariationAxisDefaultValueKey] as? NSNumber)?.doubleValue
    }

    /// Returns whether a face is of the rounded design.
    ///
    /// The rounded design of a text style has the family name of the standard design, so only
    /// the name of the face, such as `.SFUIRounded-Regular`, tells the two apart.
    private static func isRounded(_ font: UIFont) -> Bool {
        font.fontName.contains("Rounded")
    }

    /// Returns whether a face slants.
    ///
    /// The face tells, not its descriptor, because the descriptor of a face in a family without
    /// italics keeps the italic trait that it was asked for.
    private static func slants(_ font: UIFont) -> Bool {
        CTFontGetSymbolicTraits(font as CTFont).contains(.traitItalic)
    }

    /// Returns the position of a face on its font's width axis, or 100, the standard width, for
    /// a font without one.
    ///
    /// A face can draw another width than its descriptor gives. With a compressed font on iOS
    /// 26.5 (2026-12-15), the italic descriptor of the compressed width gives a semicondensed face.
    private static func widthPosition(of font: UIFont) -> Double {
        let variation = CTFontCopyVariation(font as CTFont) as? [NSNumber: NSNumber]
        return variation?[widthAxis]?.doubleValue ?? 100
    }

    /// Returns the width that a font's descriptor gives, where 0 is the standard width.
    private static func width(of font: UIFont) -> Double {
        let traits =
            font.fontDescriptor.object(forKey: .traits) as? [UIFontDescriptor.TraitKey: Any]
        return (traits?[.width] as? NSNumber)?.doubleValue ?? 0
    }

    /// Whether the font's descriptor sets the width axis directly while it reads as the standard
    /// width, so that a face of a given weight would reset the width unnoticed.
    private var setsWidthAxis: Bool {
        let key = UIFontDescriptor.AttributeName(rawValue: kCTFontVariationAttribute as String)
        let variation = font.fontDescriptor.object(forKey: key) as? [NSNumber: Any]
        return variation?[Self.widthAxis] != nil && abs(Self.width(of: font)) < 0.01
    }

    /// Whether the face slants, because the text is emphasized or the font already slants.
    private var isSlanted: Bool {
        isItalic || Self.slants(font)
    }

    /// Returns the face for the request.
    ///
    /// Strong emphasized text takes the italic face of the strong face, so that emphasis inside
    /// strong text keeps the strong weight. Otherwise the family's face comes first, because it
    /// keeps everything else that the font's descriptor holds. Faces of a given weight come
    /// next, from the heaviest that strong text may take down to the font's own weight, which
    /// keeps strong text at least as heavy as the text around it. Emphasized text in a family
    /// without an italic face, such as the rounded system font, stays upright and keeps its
    /// weight. If no face fits, the request takes the family's face.
    func pick() -> UIFont {
        if isBold, isItalic,
            let strong = FaceRequest(font: font, isBold: true, isItalic: false).fittingFace(),
            let face = FaceRequest(font: strong, isBold: false, isItalic: true).fittingFace()
        {
            return face
        }
        return fittingFace() ?? familyFace()
    }

    /// Returns the first face that fits the request, or `nil` if none does.
    ///
    /// The faces of a given weight are made only when the family's face does not fit, which
    /// keeps the usual strong and emphasized text to one lookup.
    private func fittingFace() -> UIFont? {
        guard let position = Self.position(of: font), !setsWidthAxis else {
            return nil
        }
        let family = familyFace()
        if fits(family, over: position, isHeavier: isBold, slants: isSlanted) {
            return family
        }
        var made = [(face: family, isHeavier: isBold)]
        for candidate in weightedCandidates(over: position) {
            if fits(
                candidate.face,
                over: position,
                isHeavier: candidate.isHeavier,
                slants: isSlanted
            ) {
                return candidate.face
            }
            made.append(candidate)
        }
        guard isSlanted, !made.contains(where: { Self.slants($0.face) }) else {
            return nil
        }
        return made.first {
            fits($0.face, over: position, isHeavier: $0.isHeavier, slants: false)
        }?.face
    }

    /// Returns the faces of a given weight, from the heaviest that strong text may take down to
    /// the font's own weight, each with whether it must be heavier than the font's face.
    ///
    /// The faces are made as the sequence reaches them.
    private func weightedCandidates(
        over position: Double
    ) -> some Sequence<(face: UIFont, isHeavier: Bool)> {
        let width = Self.width(of: font)
        let positions = abs(width) < 0.01 ? Self.standardPositions : Self.positions(width: width)
        let distances = positions.map { abs($0 - position) }
        let step = distances.indices.min { distances[$0] < distances[$1] } ?? 0
        var attempts: [(step: Int, isHeavier: Bool)] = []
        if isBold {
            attempts = [step + 2, step + 1].filter { $0 < positions.count }.map { ($0, true) }
        }
        attempts.append((step, false))
        return attempts.lazy.flatMap { attempt in
            let weight = LayoutStyle.weights[attempt.step]
            return [weightedFace(weight), systemFace(weight, width: width)].compactMap {
                $0.map { (face: $0, isHeavier: attempt.isHeavier) }
            }
        }
    }

    /// Returns whether a face keeps the font's family and the width it gives and draws, slants as
    /// given, and is heavier than the font's face or of the same weight.
    ///
    /// The rounded design counts too, because its text styles share the standard family name.
    private func fits(
        _ face: UIFont,
        over position: Double,
        isHeavier: Bool,
        slants: Bool
    ) -> Bool {
        guard face.familyName == font.familyName,
            Self.slants(face) == slants,
            abs(Self.width(of: face) - Self.width(of: font)) < 0.01,
            abs(Self.widthPosition(of: face) - Self.widthPosition(of: font)) < 1,
            Self.isRounded(face) == Self.isRounded(font),
            let facePosition = Self.position(of: face)
        else {
            return false
        }
        return isHeavier
            ? facePosition > position + Self.sameWeight
            : abs(facePosition - position) < Self.sameWeight
    }

    /// Returns the face that this font's descriptor gives with the weight.
    ///
    /// The descriptor loses the name of its face first, because the italic descriptor of the
    /// subheadline and footnote styles names a semibold face that ignores the weight. It keeps
    /// the font's width, which the italic descriptor drops.
    private func weightedFace(_ weight: UIFont.Weight) -> UIFont {
        var attributes = slanted(font.fontDescriptor).fontAttributes
        attributes[.name] = nil
        var traits = attributes[.traits] as? [UIFontDescriptor.TraitKey: Any] ?? [:]
        traits[.weight] = weight.rawValue
        let width = Self.width(of: font)
        if abs(width) >= 0.01 {
            traits[.width] = width
        }
        attributes[.traits] = traits
        return UIFont(
            descriptor: UIFontDescriptor(fontAttributes: attributes),
            size: font.pointSize
        )
    }

    /// Returns the face of the weight and width that the system's constructors give, with the
    /// font's design, feature settings, matrix and cascade list, or `nil` for a font outside the
    /// system's families.
    ///
    /// A system font of a fixed size ignores a weight in its descriptor, or loses its slant with
    /// one, so it needs these.
    private func systemFace(_ weight: UIFont.Weight, width: Double) -> UIFont? {
        let size = font.pointSize
        var descriptor: UIFontDescriptor
        switch font.familyName {
        case Self.monospacedFamily:
            let face = UIFont.monospacedSystemFont(ofSize: size, weight: weight)
            descriptor = Self.descriptor(slanted(face.fontDescriptor), width: width)
        case Self.systemFamily where isSlanted:
            let italic = UIFont.italicSystemFont(ofSize: size).fontDescriptor
            var traits: [UIFontDescriptor.TraitKey: Any] = [
                .weight: weight.rawValue, .symbolic: italic.symbolicTraits.rawValue,
            ]
            if abs(width) >= 0.01 {
                traits[.width] = width
            }
            descriptor = italic.addingAttributes([.traits: traits])
        case Self.systemFamily:
            let face = UIFont.systemFont(ofSize: size, weight: weight, width: UIFont.Width(width))
            descriptor = face.fontDescriptor
        case Self.serifFamily, Self.roundedFamily:
            let design: UIFontDescriptor.SystemDesign =
                font.familyName == Self.serifFamily ? .serif : .rounded
            let face = UIFont.systemFont(ofSize: size, weight: weight).fontDescriptor
            guard let designed = face.withDesign(design) else {
                return nil
            }
            descriptor = Self.descriptor(slanted(designed), width: width)
        default:
            return nil
        }
        if font.familyName == Self.systemFamily, Self.isRounded(font) {
            descriptor = descriptor.withDesign(.rounded) ?? descriptor
        }
        for key in [UIFontDescriptor.AttributeName.featureSettings, .matrix, .cascadeList] {
            if let value = font.fontDescriptor.object(forKey: key) {
                descriptor = descriptor.addingAttributes([key: value])
            }
        }
        return UIFont(descriptor: descriptor, size: size)
    }

    private static func descriptor(
        _ descriptor: UIFontDescriptor,
        width: Double
    ) -> UIFontDescriptor {
        guard abs(width) >= 0.01 else {
            return descriptor
        }
        var traits = descriptor.object(forKey: .traits) as? [UIFontDescriptor.TraitKey: Any] ?? [:]
        traits[.width] = width
        return descriptor.addingAttributes([.traits: traits])
    }

    /// Returns the bold and italic faces of the font's family, or the font when it already has
    /// those traits or its family has no such face.
    private func familyFace() -> UIFont {
        var traits = font.fontDescriptor.symbolicTraits
        if isBold {
            traits.insert(.traitBold)
        }
        if isItalic {
            traits.insert(.traitItalic)
        }
        guard traits != font.fontDescriptor.symbolicTraits,
            let descriptor = font.fontDescriptor.withSymbolicTraits(traits)
        else {
            return font
        }
        return UIFont(descriptor: descriptor, size: font.pointSize)
    }

    private func slanted(_ descriptor: UIFontDescriptor) -> UIFontDescriptor {
        guard isSlanted else {
            return descriptor
        }
        return descriptor.withSymbolicTraits(descriptor.symbolicTraits.union(.traitItalic))
            ?? descriptor
    }
}
