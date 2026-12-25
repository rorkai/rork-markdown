import CoreText
import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown

@MainActor
@Test("A font that a transform rotates gives way to the system font of the same size")
func rotatedFontGivesWayToTheSystemFont() {
    var rotation = CGAffineTransform(rotationAngle: .pi / 2)
    let system = UIFont.boldSystemFont(ofSize: 21) as CTFont
    var environment = EnvironmentValues()
    environment.font = Font(CTFontCreateCopyWithAttributes(system, 21, &rotation, nil))
    let font = MarkdownTheme(environment: environment).layoutStyle().body.font
    #expect(CTFontGetMatrix(font as CTFont).isIdentity)
    #expect(font == UIFont.systemFont(ofSize: 21, weight: .bold))
}

@Test("Every block font of the standard style turns heavier with Bold Text on")
func standardFontsFollowBoldText() {
    func fonts(_ weight: UILegibilityWeight) -> [UIFont] {
        let style = LayoutStyle.standard(for: UITraitCollection(legibilityWeight: weight))
        let header = [style.codeHeader?.font, style.codeSpan.font].compactMap(\.self)
        return style.headings.map(\.font) + [style.body.font, style.code.font] + header
    }
    let regular = fonts(.regular)
    let bold = fonts(.bold)
    #expect(regular.count == 10)
    for (normal, heavier) in zip(regular, bold) {
        #expect(normal.fontName != heavier.fontName, "\(normal.fontName) ignores Bold Text.")
    }
}

@Test(
    "Strong faces are heavier and emphasized faces keep the weight, slant, width and features, unless no face does and they take the family's face",
    arguments: [
        Font.body, .headline.monospaced(), .headline.width(.condensed),
        .system(size: 17, design: .monospaced).italic(), .system(size: 17).monospacedDigit(),
        .system(size: 17).italic().width(.condensed), .system(size: 17, design: .serif),
        .system(size: 17, design: .rounded), .system(.title, design: .serif).bold(),
        .custom("Georgia", size: 17), .title.weight(.semibold),
        .system(size: 17, weight: .light).width(.condensed), .body.monospaced().width(.condensed),
        .system(.body, design: .rounded).width(.condensed), .body.width(.compressed),
        .headline.width(.compressed),
    ],
    [LegibilityWeight.regular, .bold]
)
func facesKeepWeightSlantWidthAndFeatures(font: Font, legibility: LegibilityWeight) async {
    let base = await MainActor.run {
        var environment = EnvironmentValues()
        environment.legibilityWeight = legibility
        return font.resolve(in: environment.fontResolutionContext).ctFont as UIFont
    }
    func weight(_ font: UIFont) -> Double {
        let traits = CTFontCopyTraits(font as CTFont) as? [CFString: Any]
        let variation = CTFontCopyVariation(font as CTFont) as? [NSNumber: NSNumber]
        let position = variation?[NSNumber(value: 0x7767_6874)]?.doubleValue
        return position ?? 400 + 600 * ((traits?[kCTFontWeightTrait] as? Double) ?? 0)
    }
    func width(_ font: UIFont) -> Double {
        let traits =
            font.fontDescriptor.object(forKey: .traits) as? [UIFontDescriptor.TraitKey: Any]
        return (traits?[.width] as? NSNumber)?.doubleValue ?? 0
    }
    func widthPosition(_ font: UIFont) -> Double {
        let variation = CTFontCopyVariation(font as CTFont) as? [NSNumber: NSNumber]
        return variation?[NSNumber(value: 0x7764_7468)]?.doubleValue ?? 100
    }
    func slants(_ font: UIFont) -> Bool {
        CTFontGetSymbolicTraits(font as CTFont).contains(.traitItalic)
    }
    let isSlanted = slants(base)
    let isRounded = base.fontName.contains("Rounded")
    func familyFace(isBold: Bool, isItalic: Bool) -> UIFont {
        var traits = base.fontDescriptor.symbolicTraits
        traits.formUnion(isBold ? .traitBold : [])
        traits.formUnion(isItalic ? .traitItalic : [])
        guard traits != base.fontDescriptor.symbolicTraits,
            let descriptor = base.fontDescriptor.withSymbolicTraits(traits)
        else {
            return base
        }
        return UIFont(descriptor: descriptor, size: base.pointSize)
    }
    let faces = FontFaces()
    let strong = faces.face(of: base, isBold: true, isItalic: false)
    for (isBold, isItalic) in [(true, false), (false, true), (true, true)] {
        let face = faces.face(of: base, isBold: isBold, isItalic: isItalic)
        let name = "\(face.fontName) for \(base.fontName)"
        let family = familyFace(isBold: isBold, isItalic: isItalic)
        if face.fontName == family.fontName, abs(weight(face) - weight(family)) < 1 {
            continue
        }
        if isBold, isItalic {
            #expect(abs(weight(face) - weight(strong)) < 20, "\(name) has another weight.")
        }
        if !isBold {
            #expect(abs(weight(face) - weight(base)) < 20, "\(name) has another weight.")
        } else if weight(base) < 800 {
            #expect(weight(face) > weight(base) + 20, "\(name) is no heavier.")
        } else {
            #expect(weight(face) > weight(base) - 20, "\(name) is lighter.")
        }
        if !isRounded {
            #expect(slants(face) == (isItalic || isSlanted), "\(name) has the wrong slant.")
        }
        #expect(abs(width(face) - width(base)) < 0.01, "\(name) has another width.")
        #expect(
            abs(widthPosition(face) - widthPosition(base)) < 1,
            "\(name) draws another width."
        )
        #expect(face.fontName.contains("Rounded") == isRounded, "\(name) has another design.")
        #expect(
            (face.fontDescriptor.object(forKey: .featureSettings) == nil)
                == (base.fontDescriptor.object(forKey: .featureSettings) == nil),
            "\(name) has other feature settings."
        )
    }
}

@Test("A font that sets its width axis directly keeps that width in its strong face")
func facesKeepAWidthAxisSetDirectly() {
    let semibold = UIFont.systemFont(ofSize: 17, weight: .semibold)
    let widthAxis = NSNumber(value: 0x7764_7468)
    let descriptor = semibold.fontDescriptor.addingAttributes([
        UIFontDescriptor.AttributeName(rawValue: kCTFontVariationAttribute as String): [
            widthAxis: 60
        ]
    ])
    let base = UIFont(descriptor: descriptor, size: 17)
    let face = FontFaces().face(of: base, isBold: true, isItalic: false)
    let variation = CTFontCopyVariation(face as CTFont) as? [NSNumber: NSNumber]
    #expect(variation?[widthAxis] == 60, "\(face.fontName) has another width.")
}
