import CoreText
import Testing
import UIKit

@testable import RorkMarkdown

/// A font and the text that the core and Core Text shape with it.
struct ShapingSample: CustomTestStringConvertible, Sendable {
    let name: String
    let font: @Sendable () -> CTFont
    let text: String

    var testDescription: String { name }

    static let all: [ShapingSample] =
        [11, 17, 28, 40].map { size in
            ShapingSample(
                name: "the system font at \(Int(size)) points",
                font: { UIFont.systemFont(ofSize: size) },
                text: "Quick brown foxes jump over 0123456789 lazy dogs."
            )
        }
        + [9, 12, 17, 20, 32, 55].map { (size: CGFloat) in
            ShapingSample(
                name: "the emoji font after the system font at \(Int(size)) points",
                font: {
                    CTFontCreateForString(
                        UIFont.systemFont(ofSize: size),
                        "\u{1F600}" as CFString,
                        CFRange(location: 0, length: 2)
                    )
                },
                text: "\u{1F44D}\u{1F3FD}\u{1F600}\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"
                    + "\u{1F1EF}\u{1F1F5}\u{2764}\u{FE0F}"
            )
        } + [
            ShapingSample(
                name: "Apple Color Emoji by name at 17 points",
                font: { UIFont(name: "AppleColorEmoji", size: 17) ?? .systemFont(ofSize: 17) },
                text: "\u{1F44D}\u{1F3FD}\u{1F600}\u{2764}\u{FE0F}"
            ),
            ShapingSample(
                name: "the bold system font",
                font: { UIFont.systemFont(ofSize: 17, weight: .bold) },
                text: "Quick brown foxes jump over 0123456789 lazy dogs."
            ),
            ShapingSample(
                name: "the monospaced system font",
                font: { UIFont.monospacedSystemFont(ofSize: 15, weight: .regular) },
                text: "let total = input.reduce(0, +) * 42"
            ),
            ShapingSample(
                name: "the system font's Devanagari face at 14 points, with marks",
                font: { fallback(for: "\u{915}", size: 14) },
                text: "\u{92E}\u{947}\u{902} \u{915}\u{947}\u{915} \u{915}\u{941}\u{915}\u{941} "
                    + "\u{939}\u{93F}\u{928}\u{94D}\u{926}\u{940} \u{92A}\u{902}\u{915}"
            ),
            ShapingSample(
                name: "the system font's Devanagari face at 17 points, with marks",
                font: { fallback(for: "\u{915}", size: 17) },
                text: "\u{92E}\u{947}\u{902} \u{915}\u{947}\u{915} \u{915}\u{941}\u{915}\u{941} "
                    + "\u{939}\u{93F}\u{928}\u{94D}\u{926}\u{940} \u{92A}\u{902}\u{915}"
            ),
            ShapingSample(
                name: "the system font's Gurmukhi face at 17 points, with marks",
                font: { fallback(for: "\u{A17}", size: 17) },
                text: "\u{A17}\u{A4B}\u{A32} \u{A16}\u{A47}"
            ),
            ShapingSample(
                name: "the system font's Arabic face at 22.5 points",
                font: { fallback(for: "\u{645}", size: 22.5) },
                text:
                    "\u{645}\u{631}\u{62D}\u{628}\u{627} \u{628}\u{627}\u{644}\u{639}\u{627}\u{644}\u{645}"
            ),
            ShapingSample(
                name: "the bold system font's Thai face",
                font: { fallback(for: "\u{E01}", size: 17, weight: .bold) },
                text: "\u{E44}\u{E1B}\u{E40}\u{E2D}\u{E32}\u{E02}\u{E2D}\u{E07}"
            ),
            ShapingSample(
                name: "the system font with monospaced digits",
                font: { UIFont.monospacedDigitSystemFont(ofSize: 17, weight: .regular) },
                text: "Totals of 1,111.11 and 8,888.88 over 0123456789 days."
            ),
            ShapingSample(
                name: "Georgia",
                font: { UIFont(name: "Georgia", size: 17) ?? .systemFont(ofSize: 17) },
                text: "Quick brown foxes jump over 0123456789 lazy dogs."
            ),
            ShapingSample(
                name: "Times New Roman slanted by a quarter",
                font: {
                    transformed(
                        UIFont(name: "TimesNewRomanPSMT", size: 17) ?? .systemFont(ofSize: 17),
                        CGAffineTransform(a: 1, b: 0, c: 0.25, d: 1, tx: 0, ty: 0)
                    )
                },
                text: "AVATAR Type: quick brown foxes jump over lazy dogs."
            ),
            ShapingSample(
                name: "the system font widened, heightened and slanted",
                font: {
                    transformed(
                        UIFont.systemFont(ofSize: 17),
                        CGAffineTransform(a: 1.25, b: 0, c: 0.25, d: 1.5, tx: 0, ty: 0)
                    )
                },
                text: "AVATAR Type: quick brown foxes jump over lazy dogs."
            ),
            ShapingSample(
                name: "the system font slanted by a quarter, with ligature characters",
                font: {
                    transformed(
                        UIFont.systemFont(ofSize: 17),
                        CGAffineTransform(a: 1, b: 0, c: 0.25, d: 1, tx: 0, ty: 0)
                    )
                },
                text: "\u{133}ssel \u{FB01}ne \u{FB02}ow AVATAR Type 0123456789"
            ),
            ShapingSample(
                name: "Times New Roman slanted by a quarter, with marks",
                font: {
                    transformed(
                        UIFont(name: "TimesNewRomanPSMT", size: 17) ?? .systemFont(ofSize: 17),
                        CGAffineTransform(a: 1, b: 0, c: 0.25, d: 1, tx: 0, ty: 0)
                    )
                },
                text: "q\u{301}Q\u{302}X\u{301}W\u{30C}j\u{323}\u{301} AVATAR"
            ),
            ShapingSample(
                name: "Times New Roman slanted by a quarter and heightened, with marks",
                font: {
                    transformed(
                        UIFont(name: "TimesNewRomanPSMT", size: 17) ?? .systemFont(ofSize: 17),
                        CGAffineTransform(a: 1, b: 0, c: 0.25, d: 1.5, tx: 0, ty: 0)
                    )
                },
                text: "q\u{301}Q\u{302}X\u{301}W\u{30C}j\u{323}\u{301} AVATAR"
            ),
            ShapingSample(
                name: "Arial slanted by a quarter, with marks",
                font: {
                    transformed(
                        UIFont(name: "ArialMT", size: 17) ?? .systemFont(ofSize: 17),
                        CGAffineTransform(a: 1, b: 0, c: 0.25, d: 1, tx: 0, ty: 0)
                    )
                },
                text: "q\u{301}Q\u{302}X\u{301}W\u{30C}j\u{323}\u{301} AVATAR"
            ),
            ShapingSample(
                name: "Times New Roman slanted by a quarter, with Hebrew points",
                font: {
                    transformed(
                        UIFont(name: "TimesNewRomanPSMT", size: 17) ?? .systemFont(ofSize: 17),
                        CGAffineTransform(a: 1, b: 0, c: 0.25, d: 1, tx: 0, ty: 0)
                    )
                },
                text:
                    "\u{5E9}\u{5C1}\u{5B8}\u{5DC}\u{5D5}\u{5B9}\u{5DD} \u{5D1}\u{5BC}\u{5B0}\u{5E8}\u{5B5}"
            ),
            ShapingSample(
                name: "Arial Hebrew slanted by a quarter, with points",
                font: {
                    transformed(
                        UIFont(name: "ArialHebrew", size: 17) ?? .systemFont(ofSize: 17),
                        CGAffineTransform(a: 1, b: 0, c: 0.25, d: 1, tx: 0, ty: 0)
                    )
                },
                text:
                    "\u{5D0}\u{5B7}\u{5E9}\u{5C1}\u{5B8}\u{5DC}\u{5D5}\u{5B9}\u{5DD} \u{5D1}\u{5BC}\u{5B0}\u{5E8}\u{5B5}"
            ),
            ShapingSample(
                name: "Arial slanted by a quarter, with Hebrew points",
                font: {
                    transformed(
                        UIFont(name: "ArialMT", size: 17) ?? .systemFont(ofSize: 17),
                        CGAffineTransform(a: 1, b: 0, c: 0.25, d: 1, tx: 0, ty: 0)
                    )
                },
                text:
                    "\u{5D0}\u{5B7}\u{5E9}\u{5C1}\u{5B8}\u{5DC}\u{5D5}\u{5B9}\u{5DD} \u{5D1}\u{5BC}\u{5B0}\u{5E8}\u{5B5}"
            ),
            ShapingSample(
                name: "Arial slanted by a quarter, with a grave accent that starts the line",
                font: {
                    transformed(
                        UIFont(name: "ArialMT", size: 17) ?? .systemFont(ofSize: 17),
                        CGAffineTransform(a: 1, b: 0, c: 0.25, d: 1, tx: 0, ty: 0)
                    )
                },
                text: "\u{300}a"
            ),
            ShapingSample(
                name: "Arial narrowed and slanted back, with an acute accent that starts the line",
                font: {
                    transformed(
                        UIFont(name: "ArialMT", size: 17) ?? .systemFont(ofSize: 17),
                        CGAffineTransform(a: 0.8, b: 0, c: -0.2, d: 1.1, tx: 0, ty: 0)
                    )
                },
                text: "\u{301}a"
            ),
            ShapingSample(
                name: "Arial widened, with an acute accent that starts the line",
                font: {
                    transformed(
                        UIFont(name: "ArialMT", size: 17) ?? .systemFont(ofSize: 17),
                        CGAffineTransform(a: 1.3, b: 0, c: 0, d: 1, tx: 0, ty: 0)
                    )
                },
                text: "\u{301}a"
            ),
            ShapingSample(
                name: "the system font with its ninth stylistic set, slanted by a quarter",
                font: {
                    let font = UIFont.systemFont(ofSize: 17)
                    let descriptor = font.fontDescriptor.addingAttributes([
                        .featureSettings: [
                            [
                                UIFontDescriptor.FeatureKey(
                                    rawValue: kCTFontOpenTypeFeatureTag as String
                                ):
                                    "ss09",
                                UIFontDescriptor.FeatureKey(
                                    rawValue: kCTFontOpenTypeFeatureValue as String
                                ): 1,
                            ]
                        ]
                    ])
                    return transformed(
                        UIFont(descriptor: descriptor, size: 17),
                        CGAffineTransform(a: 1, b: 0, c: 0.25, d: 1, tx: 0, ty: 0)
                    )
                },
                text: "AV 1/x x\u{B2}x\u{B3}a AVATAR Type 3/4"
            ),
            ShapingSample(
                name: "Hiragino Sans with proportional punctuation, slanted by a quarter",
                font: {
                    let font = UIFont(name: "HiraginoSans-W3", size: 17) ?? .systemFont(ofSize: 17)
                    let descriptor = font.fontDescriptor.addingAttributes([
                        .featureSettings: [
                            [
                                UIFontDescriptor.FeatureKey.type: kTextSpacingType,
                                UIFontDescriptor.FeatureKey.selector: kAltProportionalTextSelector,
                            ]
                        ]
                    ])
                    return transformed(
                        UIFont(descriptor: descriptor, size: 17),
                        CGAffineTransform(a: 1, b: 0, c: 0.25, d: 1, tx: 0, ty: 0)
                    )
                },
                text: FeatureSample.japanese
            ),
        ]
}

/// A feature setting, a font in which it changes glyphs and the text that shows the change.
struct FeatureSample: CustomTestStringConvertible, Sendable {
    /// A feature setting in one of the two forms that `kCTFontFeatureSettingsAttribute` takes.
    enum Setting: Sendable {
        /// A feature type and selector of Apple's font feature registry.
        case apple(type: Int, selector: Int)

        /// An OpenType feature tag and its value.
        case openType(tag: String, value: Int)

        /// Two settings, in this order.
        indirect case both(Setting, Setting)
    }

    let setting: Setting
    let fontName: String
    var text = Self.latin
    let font: @Sendable () -> CTFont

    static let latin =
        "Office fifl ffi ffl Th st ct 0123456789 1/2 3/4 a-B (H) [A] {B} @ x2 H2O Q: ¿Ga? ¡R! 7th "
        + "1st No. -- ... 'q' \"Q\" ?! QRSTJ& 12:34"

    static let japanese =
        "\u{3001}A AV\u{3001}A \u{300C}\u{5F15}\u{53F7}\u{300D}\u{3002}\u{3042}\u{30A2}\u{30FC}"
        + "\u{FF08}\u{FF09}\u{8FBA}\u{9AD8}\u{5D0E}\u{5409}1234 \u{4E08}\u{4EA4}\u{4F7F}\u{4FA0}"
        + "\u{4FAD}\u{4FBF}\u{5026}\u{5049}\u{50C5}\u{5132}\u{514E}\u{51A4}\u{537F}\u{50CA}"
        + "\u{5154}\u{51CB}\u{5265}\u{5036}\u{53F1}\u{5451}\u{5516}\u{4E07}\u{4E0E}\u{4E21}"
        + "\u{9BF5}"

    var testDescription: String {
        "\(Self.description(of: setting)) in \(fontName)"
    }

    var attributes: [[CFString: Any]] {
        Self.attributes(of: setting)
    }

    private static func description(of setting: Setting) -> String {
        switch setting {
        case let .apple(type, selector):
            "type \(type) selector \(selector)"
        case let .openType(tag, value):
            "\(tag) at \(value)"
        case let .both(first, second):
            "\(description(of: first)) and \(description(of: second))"
        }
    }

    private static func attributes(of setting: Setting) -> [[CFString: Any]] {
        switch setting {
        case let .apple(type, selector):
            [
                [
                    kCTFontFeatureTypeIdentifierKey: type,
                    kCTFontFeatureSelectorIdentifierKey: selector,
                ]
            ]
        case let .openType(tag, value):
            [[kCTFontOpenTypeFeatureTag: tag, kCTFontOpenTypeFeatureValue: value]]
        case let .both(first, second):
            attributes(of: first) + attributes(of: second)
        }
    }

    static func named(_ setting: Setting, _ name: String) -> FeatureSample {
        FeatureSample(setting: setting, fontName: name) {
            UIFont(name: name, size: 17) ?? .systemFont(ofSize: 17)
        }
    }

    static func hiragino(_ setting: Setting) -> FeatureSample {
        FeatureSample(setting: setting, fontName: "HiraginoSans-W3", text: japanese) {
            UIFont(name: "HiraginoSans-W3", size: 17) ?? .systemFont(ofSize: 17)
        }
    }

    static func system(
        _ setting: Setting,
        design: UIFontDescriptor.SystemDesign = .default,
        name: String = "the system font"
    ) -> FeatureSample {
        FeatureSample(setting: setting, fontName: name) {
            let font = UIFont.systemFont(ofSize: 17)
            return UIFont(
                descriptor: font.fontDescriptor.withDesign(design) ?? font.fontDescriptor,
                size: 17
            )
        }
    }

    static let all: [FeatureSample] = [
        named(.apple(type: kLigaturesType, selector: kCommonLigaturesOnSelector), "Menlo-Regular"),
        named(
            .apple(type: kLigaturesType, selector: kCommonLigaturesOffSelector),
            "AvenirNext-Regular"
        ),
        named(
            .apple(type: kLigaturesType, selector: kRareLigaturesOnSelector),
            "AvenirNext-Regular"
        ),
        named(
            .apple(type: kLigaturesType, selector: kHistoricalLigaturesOnSelector),
            "Baskerville"
        ),
        system(.apple(type: kNumberSpacingType, selector: kMonospacedNumbersSelector)),
        named(
            .apple(type: kNumberSpacingType, selector: kProportionalNumbersSelector),
            "HelveticaNeue"
        ),
        system(.apple(type: kVerticalPositionType, selector: kSuperiorsSelector)),
        system(.apple(type: kVerticalPositionType, selector: kInferiorsSelector)),
        system(.apple(type: kVerticalPositionType, selector: kOrdinalsSelector)),
        named(
            .apple(type: kVerticalPositionType, selector: kScientificInferiorsSelector),
            "HiraginoSans-W3"
        ),
        named(
            .apple(type: kFractionsType, selector: kVerticalFractionsSelector),
            "HiraginoSans-W3"
        ),
        system(.apple(type: kFractionsType, selector: kDiagonalFractionsSelector)),
        named(
            .apple(type: kTypographicExtrasType, selector: kSlashedZeroOnSelector),
            "HiraginoSans-W3"
        ),
        system(
            .apple(type: kNumberCaseType, selector: kLowerCaseNumbersSelector),
            design: .serif,
            name: "the serif system font"
        ),
        named(
            .apple(type: kNumberCaseType, selector: kUpperCaseNumbersSelector),
            "HoeflerText-Regular"
        ),
        named(.apple(type: kTextSpacingType, selector: kMonospacedTextSelector), "HiraginoSans-W3"),
        named(.apple(type: kTextSpacingType, selector: kHalfWidthTextSelector), "HiraginoSans-W3"),
        system(.apple(type: kCaseSensitiveLayoutType, selector: kCaseSensitiveLayoutOnSelector)),
        system(.apple(type: kLowerCaseType, selector: kLowerCaseSmallCapsSelector)),
        system(.apple(type: kUpperCaseType, selector: kUpperCaseSmallCapsSelector)),
        system(.apple(type: kStylisticAlternativesType, selector: kStylisticAltOneOnSelector)),
        system(.apple(type: kStylisticAlternativesType, selector: kStylisticAltTwoOnSelector)),
        system(.apple(type: kStylisticAlternativesType, selector: kStylisticAltThreeOnSelector)),
        system(
            .apple(type: kStylisticAlternativesType, selector: kStylisticAltFourOnSelector),
            design: .monospaced,
            name: "the monospaced system font"
        ),
        system(.apple(type: kStylisticAlternativesType, selector: kStylisticAltSixOnSelector)),
        system(.apple(type: kStylisticAlternativesType, selector: kStylisticAltSevenOnSelector)),
        system(.openType(tag: "cv01", value: 1)),
        hiragino(.apple(type: kCharacterShapeType, selector: kTraditionalCharactersSelector)),
        hiragino(.apple(type: kTextSpacingType, selector: kThirdWidthTextSelector)),
        hiragino(.apple(type: kTextSpacingType, selector: kQuarterWidthTextSelector)),
        hiragino(.apple(type: kTextSpacingType, selector: kAltProportionalTextSelector)),
        hiragino(.apple(type: kTextSpacingType, selector: kAltHalfWidthTextSelector)),
        hiragino(.openType(tag: "halt", value: 1)),
        hiragino(.apple(type: kRubyKanaType, selector: kRubyKanaOnSelector)),
        hiragino(.apple(type: kItalicCJKRomanType, selector: kCJKItalicRomanOnSelector)),
        hiragino(.apple(type: kAlternateKanaType, selector: kAlternateHorizKanaOnSelector)),
        hiragino(.apple(type: kCharacterAlternativesType, selector: 1)),
        hiragino(.apple(type: kCharacterAlternativesType, selector: 2)),
        hiragino(.apple(type: kCharacterShapeType, selector: kJIS1978CharactersSelector)),
        hiragino(.apple(type: kCharacterShapeType, selector: kJIS1983CharactersSelector)),
        hiragino(.apple(type: kCharacterShapeType, selector: kJIS1990CharactersSelector)),
        hiragino(.apple(type: kCharacterShapeType, selector: kExpertCharactersSelector)),
        hiragino(.apple(type: kCharacterShapeType, selector: kNLCCharactersSelector)),
        hiragino(.apple(type: kTextSpacingType, selector: kProportionalTextSelector)),
        hiragino(.openType(tag: "halt", value: 2)),
        hiragino(.both(.openType(tag: "palt", value: 1), .openType(tag: "halt", value: 1))),
        hiragino(.both(.openType(tag: "halt", value: 1), .openType(tag: "palt", value: 1))),
        system(.apple(type: kContextualAlternatesType, selector: kContextualAlternatesOffSelector)),
        named(.apple(type: kLetterCaseType, selector: kSmallCapsSelector), "HoeflerText-Regular"),
        hiragino(.openType(tag: "trad", value: 2)),
        hiragino(
            .both(
                .openType(tag: "aalt", value: 1),
                .apple(type: kCharacterAlternativesType, selector: 2)
            )
        ),
        FeatureSample(
            setting: .apple(type: kLigaturesType, selector: kRequiredLigaturesOffSelector),
            fontName: "GeezaPro",
            text: "\u{644}\u{627} \u{633}\u{644}\u{627}\u{645}"
        ) {
            UIFont(name: "GeezaPro", size: 17) ?? .systemFont(ofSize: 17)
        },
    ]
}

/// Returns the font that Core Text picks after the system font at `size` points and `weight` for
/// `character`.
private func fallback(
    for character: String,
    size: CGFloat,
    weight: UIFont.Weight = .regular
) -> CTFont {
    CTFontCreateForString(
        UIFont.systemFont(ofSize: size, weight: weight),
        character as CFString,
        CFRange(location: 0, length: (character as NSString).length)
    )
}

/// Returns a font with a matrix that transforms its glyphs.
private func transformed(_ font: CTFont, _ matrix: CGAffineTransform) -> CTFont {
    var matrix = matrix
    return CTFontCreateWithFontDescriptor(
        CTFontCopyFontDescriptor(font),
        CTFontGetSize(font),
        &matrix
    )
}

/// Returns the glyphs that the core shapes a line of text into for a reader with `languages`, with
/// the distance in points of each from the start of the line and its height in points above the
/// baseline.
private func coreGlyphs(
    _ font: CTFont,
    _ text: String,
    languages: [String] = Locale.preferredLanguages
) throws -> [(id: CGGlyph, x: Double, y: Double)] {
    let state = try CoreFontState(languages: languages)
    let instance = try state.add(font)
    let lineGroups = try state.displayList(
        for: text,
        runs: [
            CoreFontState.StyleRun(range: 0..<text.utf8.count, fontInstance: instance, textStyle: 0)
        ],
        style: CoreFontState.ParagraphStyle(width: .infinity)
    ).lineGroups
    return lineGroups.flatMap { group in
        group.lines.flatMap { line in
            line.runIndices.flatMap { runIndex in
                let run = group.run(at: runIndex)
                return run.glyphIndices.enumerated().map { order, index in
                    let glyph = group.glyph(at: index)
                    let down =
                        run.verticalOffsetIndices.isEmpty
                        ? 0 : group.verticalOffset(at: run.verticalOffsetIndices.lowerBound + order)
                    return (id: glyph.id, x: Double(run.x + glyph.x), y: Double(-down))
                }
            }
        }
    }
}

/// Returns the glyphs that Core Text shapes a line of text in `language` into, with the distance in
/// points of each from the start of the line and its height in points above the baseline, both
/// after the run's text matrix.
private func coreTextGlyphs(
    _ font: CTFont,
    _ text: String,
    language: String? = nil
) -> [(id: CGGlyph, x: Double, y: Double)] {
    var attributes: [NSAttributedString.Key: Any] = [.font: font]
    attributes[NSAttributedString.Key(kCTLanguageAttributeName as String)] = language
    let line = CTLineCreateWithAttributedString(
        NSAttributedString(string: text, attributes: attributes)
    )
    return (CTLineGetGlyphRuns(line) as? [CTRun] ?? []).flatMap { run in
        let count = CTRunGetGlyphCount(run)
        var glyphs = [CGGlyph](repeating: 0, count: count)
        var positions = [CGPoint](repeating: .zero, count: count)
        CTRunGetGlyphs(run, CFRange(location: 0, length: count), &glyphs)
        CTRunGetPositions(run, CFRange(location: 0, length: count), &positions)
        let matrix = CTRunGetTextMatrix(run)
        return zip(glyphs, positions).map { glyph, position in
            let placed = position.applying(matrix)
            return (id: glyph, x: Double(placed.x), y: Double(placed.y))
        }
    }
}

/// Expects the core to shape a line of text into the glyphs that Core Text gives, each within
/// 0.01 points of where Core Text puts it.
private func expectCoreShapesLikeCoreText(_ font: CTFont, _ text: String) throws {
    try expectSameGlyphs(coreGlyphs(font, text), coreTextGlyphs(font, text))
}

/// Expects the glyphs of the core to be those of Core Text, each within 0.01 points of where Core
/// Text puts it.
private func expectSameGlyphs(
    _ core: [(id: CGGlyph, x: Double, y: Double)],
    _ coreText: [(id: CGGlyph, x: Double, y: Double)]
) {
    #expect(core.map(\.id) == coreText.map(\.id))
    let largestDifference =
        zip(core, coreText).map { max(abs($0.x - $1.x), abs($0.y - $1.y)) }.max() ?? 0
    #expect(largestDifference < 0.01, "A glyph sits \(largestDifference) points from Core Text's.")
}

@Test(
    "A font from the provider shapes to the glyphs and positions that Core Text gives",
    arguments: ShapingSample.all
)
func providerShapesLikeCoreText(sample: ShapingSample) throws {
    try expectCoreShapesLikeCoreText(sample.font(), sample.text)
}

/// Core Text gets the language from an attribute of the text.
///
/// A process cannot change its preferred languages, and the attribute gives the system font the
/// same forms. `other` is a language that is written in the same script with the general forms. An
/// attribute in another script would leave the forms to the languages of the simulator.
///
/// `version` is the first version of iOS whose system fonts have forms for the language. The font
/// for Devanagari has none for Marathi in iOS 26.
@Test(
    "The system font and the fonts it falls back to take the letter forms of the reader's language",
    arguments: [
        ("fi ş", ["tr"], other: "en", version: 26), ("ş ţ", ["ro"], other: "en", version: 26),
        ("вгджзийклптцшщъьюб", ["en", "bg"], other: "ru", version: 26),
        ("б", ["sr"], other: "ru", version: 26), ("शल", ["en", "mr"], other: "hi", version: 27),
    ]
)
func systemFontTakesFormsOfLanguage(
    text: String,
    languages: [String],
    other: String,
    version: Int
) throws {
    let font = UIFont.systemFont(ofSize: 17)
    let core = try coreGlyphs(font, text, languages: languages)
    expectSameGlyphs(core, coreTextGlyphs(font, text, language: languages.last))
    if ProcessInfo.processInfo.operatingSystemVersion.majorVersion >= version {
        #expect(core.map(\.id) != coreTextGlyphs(font, text, language: other).map(\.id))
    }
}

@Test("A font takes the letter forms of the reader's language only where it is a fallback")
func namedFontTakesNoFormsOfLanguage() throws {
    let times = try #require(UIFont(name: "TimesNewRomanPS-BoldItalicMT", size: 17))
    let general = coreTextGlyphs(times, "ţ")
    let romanian = coreTextGlyphs(times, "ţ", language: "ro")
    #expect(general.map(\.id) != romanian.map(\.id))
    try expectSameGlyphs(coreGlyphs(times, "ţ", languages: ["ro"]), general)

    let charter = try #require(UIFont(name: "Charter-BlackItalic", size: 17))
    try expectSameGlyphs(coreGlyphs(charter, "ţ", languages: ["ro"]), romanian)
}

@Test(
    "Layouts share a font state until it holds too many fonts and has served as many layouts",
    arguments: [
        (fonts: 4, kept: 12), (fonts: 5, kept: 4), (fonts: 16, kept: 12), (fonts: 17, kept: 0),
    ]
)
func sharedFontStateMakesWayForANewOne(fonts: Int, kept: Int) throws {
    let states = SharedFontStates(fontLimit: 4)
    let state = try #require(states.stateForLayout())
    for size in 0..<fonts {
        _ = try state.add(UIFont.systemFont(ofSize: 12 + CGFloat(size)))
    }
    #expect((0..<12).prefix { _ in states.stateForLayout() === state }.count == kept)
}

@Test("Equal fonts of two font states share an index in a third state and in a style")
func equalFontsOfTwoStatesShareAnIndex() throws {
    func fonts(of texts: [String]) throws -> [CTFont] {
        let state = try CoreFontState()
        for text in texts {
            _ = try coreLayout(of: TestDocument([.paragraph([.text(text)])]), fonts: state)
        }
        return (0..<UInt16(state.fontCount)).compactMap { state.font(at: $0) }
    }
    let texts = ["漢字", "한국어", "→", "😀"]
    let picked = try fonts(of: texts)
    let listed = try fonts(of: ["A\u{E01EF}"] + texts)
    let state = try CoreFontState()
    let indices = try picked.map { try state.instance(of: $0) }
    var shared: [CTFont] = []
    for font in listed {
        for (other, index) in zip(picked, indices) where CFEqual(font, other) {
            #expect(try state.instance(of: font) == index)
            var style = TextSize.standard.style
            style.headings[0].font = font as UIFont
            style.headings[1].font = other as UIFont
            #expect(CoreLayoutStyle(style).fonts.count { CFEqual($0, font) } == 1)
            shared.append(font)
        }
    }
    #expect(shared.contains { CTFontGetSymbolicTraits($0).contains(.traitColorGlyphs) })
}

@Test("A layout draws after the font state that it was built with is freed")
func layoutOutlivesItsFontState() throws {
    let document = TestDocument([.paragraph([.text("Bread 面包 🍞")])])
    func makeLayout(with fonts: CoreFontState) throws -> CoreBlockLayout {
        try CoreBlockLayout.layout(
            element: document.elements[0],
            style: TextSize.standard.style,
            width: LayoutSample.width,
            fonts: fonts
        )
    }
    func ink(of layout: CoreBlockLayout) -> InkCanvas {
        InkCanvas(width: layout.width, height: layout.height) { context in
            layout.draw(lines: layout.lines.indices, in: context, for: .standard)
        }
    }
    let kept = try CoreFontState()
    var state: CoreFontState? = try CoreFontState()
    weak let freed = state
    let layout = try makeLayout(with: #require(state))
    state = nil
    #expect(freed == nil)
    #expect(try ink(of: layout).differingPixels(from: ink(of: makeLayout(with: kept))) == 0)
}

@Test("A face created from the data of the emoji font's file shapes like Core Text")
func emojiFaceFromItsDataShapesLikeCoreText() throws {
    let installed = CTFontCreateForString(
        UIFont.systemFont(ofSize: 17),
        "\u{1F600}" as CFString,
        CFRange(location: 0, length: 2)
    )
    let name = CTFontCopyPostScriptName(installed) as String
    let url = try #require(CTFontCopyAttribute(installed, kCTFontURLAttribute) as? URL)
    let descriptors = try #require(
        CTFontManagerCreateFontDescriptorsFromData(try Data(contentsOf: url) as CFData)
            as? [CTFontDescriptor]
    )
    let descriptor = try #require(
        descriptors.first {
            CTFontDescriptorCopyAttribute($0, kCTFontNameAttribute) as? String == name
        }
    )
    try expectCoreShapesLikeCoreText(
        CTFontCreateWithFontDescriptor(descriptor, 17, nil),
        "\u{1F44D}\u{1F3FD}\u{1F600}\u{2764}\u{FE0F}"
    )
}

@Test(
    "A feature setting of a font shapes to the glyphs and positions that Core Text gives",
    arguments: FeatureSample.all
)
func featureSettingShapesLikeCoreText(sample: FeatureSample) throws {
    let base = sample.font()
    let descriptor = CTFontDescriptorCreateCopyWithAttributes(
        CTFontCopyFontDescriptor(base),
        [kCTFontFeatureSettingsAttribute: sample.attributes] as CFDictionary
    )
    let font = CTFontCreateWithFontDescriptor(descriptor, CTFontGetSize(base), nil)
    let with = coreTextGlyphs(font, sample.text)
    let without = coreTextGlyphs(base, sample.text)
    #expect(
        with.map(\.id) != without.map(\.id) || with.map(\.x) != without.map(\.x),
        "Core Text gives the same glyphs and positions without the setting."
    )
    try expectCoreShapesLikeCoreText(font, sample.text)
}

@Test("A setting that Core Text reports keeps its value unless a selector turns it on or off")
func reportedSettingKeepsItsValue() {
    func converted(
        _ tag: String,
        _ value: Int,
        selector: (type: Int, selector: Int)? = nil
    ) -> [CoreFontState.OpenTypeFeature] {
        var setting: [String: Any] = [
            kCTFontOpenTypeFeatureTag as String: tag,
            kCTFontOpenTypeFeatureValue as String: value,
        ]
        if let selector {
            setting[kCTFontFeatureTypeIdentifierKey as String] = selector.type
            setting[kCTFontFeatureSelectorIdentifierKey as String] = selector.selector
        }
        return CoreFontState.openTypeSettings(setting)
    }
    #expect(converted("swsh", 2) == [.init(tag: "swsh", value: 2)])
    #expect(converted("cswh", 3) == [.init(tag: "cswh", value: 3)])
    #expect(
        converted("swsh", 4, selector: (kContextualAlternatesType, kSwashAlternatesOnSelector))
            == [.init(tag: "swsh", value: 1)]
    )
    #expect(
        converted("aalt", 2, selector: (kCharacterAlternativesType, 2))
            == [.init(tag: "aalt", value: 2)]
    )
}

/// A font whose lines the core and TextKit 2 stack, and the text that fills them.
///
/// The emoji of a sample stay on one line, because the core grows a line whose ink reaches into
/// the ink of the line above, which TextKit 2 does not do on the iOS 26.5 and 27.2 simulators
/// (2026-12-20).
struct LineBoxSample: CustomTestStringConvertible, Sendable {
    let name: String
    let font: @Sendable () -> UIFont
    /// The text, whose words each fit the line at every size of the samples.
    ///
    /// TextKit 2 hyphenates a word wider than its line and the core does not, as issue #199
    /// records.
    var text = "Quick brown foxes jump over the lazy dogs"

    var testDescription: String { name }

    static let all: [LineBoxSample] =
        [
            ("AvenirNext-Regular", 15, 0.9),
            ("AvenirNext-Regular", 18, 0.75),
            ("AvenirNext-Regular", 30, 1.05),
            ("Zapfino", 32.8, 1),
            ("Helvetica", 17, 1),
            ("TimesNewRomanPSMT", 17, 1),
        ].map { (name: String, size: CGFloat, d: CGFloat) in
            LineBoxSample(name: "\(name) at \(size) points, heightened by \(d)") {
                let font = transformed(
                    UIFont(name: name, size: size) ?? .systemFont(ofSize: size),
                    CGAffineTransform(a: 1, b: 0, c: 0, d: d, tx: 0, ty: 0)
                )
                return font as UIFont
            }
        }
        + [
            (UIFont.TextStyle.body, UIContentSizeCategory.extraSmall),
            (.body, .large),
            (.body, .accessibilityExtraExtraExtraLarge),
            (.footnote, .large),
            (.title1, .extraExtraExtraLarge),
        ].map { style, size in
            LineBoxSample(name: "the \(style.rawValue) style at \(size.rawValue)") {
                UIFont.preferredFont(
                    forTextStyle: style,
                    compatibleWith: UITraitCollection(preferredContentSizeCategory: size)
                )
            }
        }
        + [12, 17].map { (size: CGFloat) in
            LineBoxSample(
                name: "the system font at \(Int(size)) points with emoji",
                font: { .systemFont(ofSize: size) },
                text: "Hamburgefonstiv \u{1F600} quick brown foxes jump over the lazy dogs"
            )
        }
        + [
            LineBoxSample(
                name: "the system font with Devanagari and Hangul",
                font: { .systemFont(ofSize: 17) },
                text: "Hamburgefonstiv \u{0915}\u{094D}\u{0937} quick \u{D55C}\u{AE00} jump over"
            ),
            LineBoxSample(
                name: "Helvetica with emoji",
                font: { UIFont(name: "Helvetica", size: 17) ?? .systemFont(ofSize: 17) },
                text: "Hamburgefonstiv \u{1F600} quick brown foxes jump over the lazy dogs"
            ),
        ]
}

/// Returns the top, the height and the baseline of each line that TextKit 2 lays the text out in.
///
/// The text's attributes name the fonts that fallback picks, as in the renderer, because TextKit 2
/// counts the metrics of a font only when the attributes name it.
private func textKitLineBoxes(
    _ text: String,
    font: UIFont,
    minimumLineHeight: CGFloat,
    width: CGFloat
) -> [[CGFloat]] {
    let storage = NSTextContentStorage()
    let layoutManager = NSTextLayoutManager()
    storage.addTextLayoutManager(layoutManager)
    let container = NSTextContainer(size: CGSize(width: width, height: 0))
    container.lineFragmentPadding = 0
    layoutManager.textContainer = container
    let paragraph = NSMutableParagraphStyle()
    paragraph.minimumLineHeight = minimumLineHeight
    let string = NSMutableAttributedString(
        string: text,
        attributes: [.font: font, .paragraphStyle: paragraph]
    )
    string.fixAttributes(in: NSRange(location: 0, length: string.length))
    storage.attributedString = string
    var boxes: [[CGFloat]] = []
    let start = layoutManager.documentRange.location
    layoutManager.enumerateTextLayoutFragments(from: start, options: [.ensuresLayout]) { fragment in
        for line in fragment.textLineFragments {
            let top = fragment.layoutFragmentFrame.minY + line.typographicBounds.minY
            boxes.append([top, line.typographicBounds.height, top + line.glyphOrigin.y])
        }
        return true
    }
    return boxes
}

/// Compares the top, height and baseline of each line with those of TextKit 2.
///
/// Lines without a minimum line height are checked only for a font whose leading is not negative,
/// because TextKit 2 then moves each line after the first up by the leading, while the core counts
/// it as 0. The renderer always sets a minimum of at least the font's line height, under which
/// TextKit 2 ignores a negative leading too.
@Test(
    "A line box holds the ascent, descent and leading that UIKit gives the fonts of its text",
    arguments: LineBoxSample.all
)
func lineBoxesStackAsTextKitStacksThem(sample: LineBoxSample) throws {
    let font = sample.font()
    let state = try CoreFontState()
    let instance = try state.add(font)
    let width: CGFloat = 180
    let minimums = CTFontGetLeading(font) < 0 ? [font.lineHeight] : [0, font.lineHeight]
    for minimum in minimums {
        let lines = try state.displayList(
            for: sample.text,
            runs: [
                CoreFontState.StyleRun(
                    range: 0..<sample.text.utf8.count,
                    fontInstance: instance,
                    textStyle: 0
                )
            ],
            style: CoreFontState.ParagraphStyle(width: width, minimumLineHeight: minimum)
        ).lineGroups.flatMap(\.lines)
        let core = lines.map { [CGFloat($0.top), CGFloat($0.height), CGFloat($0.baseline)] }
        let expected = textKitLineBoxes(
            sample.text,
            font: font,
            minimumLineHeight: minimum,
            width: width
        )
        #expect(core.count == expected.count, "\(core) instead of \(expected)")
        let matches = zip(core, expected).allSatisfy { line, textKit in
            zip(line, textKit).allSatisfy { abs($0 - $1) <= 0.01 }
        }
        #expect(matches, "\(core) instead of \(expected) with a minimum of \(minimum)")
    }
}

/// Text in the system font at 17 points that needs fonts the system font lacks, with an optional
/// range of UTF-16 code units in the bold system font.
struct FallbackSample: CustomTestStringConvertible, Sendable {
    let name: String
    let text: String
    var bold: Range<Int>? = nil

    /// The PostScript name of the font that the text is set in, or nil for the system font.
    var font: String? = nil

    /// The characters that the descriptor of the font limits it to, or nil for a descriptor that
    /// holds no character set.
    var characterSet: String? = nil

    /// The PostScript names of the fonts that the descriptor of the font lists as its cascade
    /// list, or nil for a descriptor that lists none.
    var cascade: [String]? = nil

    var testDescription: String { name }

    static let all: [FallbackSample] = [
        FallbackSample(name: "Han after a space", text: "abc 漢字"),
        FallbackSample(name: "Han after Hangul", text: "한국어漢字"),
        FallbackSample(name: "an ideographic comma after Hangul", text: "한국어、"),
        FallbackSample(name: "Han, then Hangul, then Han", text: "漢字한국어漢字"),
        FallbackSample(name: "Han with a combining acute accent", text: "中\u{301}"),
        FallbackSample(name: "Han with its second character bold", text: "漢字", bold: 1..<2),
        FallbackSample(name: "a heart in emoji presentation", text: "❤️"),
        FallbackSample(name: "a heart in text presentation", text: "❤︎"),
        FallbackSample(
            name: "hearts in emoji, then text presentation",
            text: "❤️❤︎"
        ),
        FallbackSample(
            name: "hearts in text, then emoji presentation",
            text: "❤︎❤️"
        ),
        FallbackSample(name: "a bare heart after a heart in emoji presentation", text: "❤️❤"),
        FallbackSample(name: "a keycap", text: "1️⃣"),
        FallbackSample(name: "a flag", text: "🇯🇵"),
        FallbackSample(name: "a lone regional indicator", text: "🇯"),
        FallbackSample(name: "an emoji between Latin letters", text: "a😀b"),
        FallbackSample(name: "Thai", text: "สวัสดีครับ"),
        FallbackSample(name: "Burmese", text: "မြန်မာစာ"),
        FallbackSample(name: "Arabic", text: "مرحبا بالعالم"),
        FallbackSample(name: "Hebrew", text: "שלום עולם"),
        FallbackSample(name: "Devanagari", text: "नमस्ते"),
        FallbackSample(name: "a bare heart after an emoji", text: "😀❤"),
        FallbackSample(name: "a bare sun after an emoji", text: "😀☀"),
        FallbackSample(name: "a bare heart after a flag", text: "🇯🇵❤"),
        FallbackSample(name: "a coffee cup after an envelope after an emoji", text: "😀✉☕"),
        FallbackSample(
            name: "an envelope after an envelope in text presentation",
            text: "✉︎✉"
        ),
        FallbackSample(name: "a coffee cup in Menlo", text: "☕", font: "Menlo-Regular"),
        FallbackSample(
            name: "a coffee cup after an envelope in text presentation after an emoji",
            text: "😀✉︎☕"
        ),
        FallbackSample(name: "Han after Hangul and an emoji", text: "가♨️漢"),
        FallbackSample(name: "Han after a private use character", text: "\u{E000}你好世界"),
        FallbackSample(name: "a circled ideograph after Han", text: "漢㊗"),
        FallbackSample(
            name: "a smiling face in text presentation in Menlo",
            text: "☺︎",
            font: "Menlo-Regular"
        ),
        FallbackSample(name: "a bare smiling face in Menlo", text: "☺", font: "Menlo-Regular"),
        FallbackSample(
            name: "Han with a combining acute accent in a font with its own cascade list",
            text: "中\u{301}",
            font: "HelveticaNeue",
            cascade: ["PingFangSC-Regular", "HiraMinProN-W6"]
        ),
        FallbackSample(
            name: "a gear in text presentation after a playing card",
            text: "🂡⚙︎"
        ),
        FallbackSample(
            name: "Han with an ideographic variation selector after kana in Georgia",
            text: "あ辻\u{E0100}",
            font: "Georgia"
        ),
        FallbackSample(name: "Han with an ideographic variation selector", text: "辻\u{E0100}"),
        FallbackSample(name: "a letter with a standardized variation selector", text: "A\u{FE00}"),
        FallbackSample(
            name: "Han with a variation selector that a later font of the cascade list has",
            text: "辻\u{E010A}"
        ),
        FallbackSample(
            name: "Han with a variation selector that no font has, in PingFang SC",
            text: "辻\u{E01EF}",
            font: "PingFangSC-Regular"
        ),
        FallbackSample(
            name: "Han with an ideographic variation sequence that Hiragino Sans lists",
            text: "辻\u{E0100}",
            font: "HiraginoSans-W3"
        ),
        FallbackSample(
            name: "a letter with a combining low line after kana in Georgia",
            text: "あe\u{332}",
            font: "Georgia"
        ),
        FallbackSample(
            name: "a letter in Menlo with an empty character set",
            text: "e",
            font: "Menlo-Regular",
            characterSet: ""
        ),
        FallbackSample(
            name: "Han with an ideographic variation selector that the character set leaves out",
            text: "辻\u{E0100}",
            font: "HiraginoSans-W3",
            characterSet: "辻"
        ),
        FallbackSample(
            name: "an emoji with both a text presentation selector and a standardized one",
            text: "\u{26F3}\u{FE0E}\u{FE00}",
            font: "AppleColorEmoji"
        ),
        FallbackSample(
            name: "a Hangul filler with a standardized variation selector",
            text: "\u{115F}\u{FE00}"
        ),
        FallbackSample(
            name: "a symbol in text presentation with a standardized variation selector",
            text: "\u{2600}\u{FE0E}\u{FE00}",
            font: "AppleSymbols"
        ),
        FallbackSample(
            name: "an emoji with a standardized variation selector that its font holds",
            text: "\u{26AA}\u{FE00}",
            font: "HiraginoSans-W3"
        ),
        FallbackSample(
            name: "a Mongolian free variation selector on its own",
            text: "\u{180B}"
        ),
        FallbackSample(
            name: "a copyright sign in text presentation",
            text: "©︎"
        ),
        FallbackSample(name: "a digit in text presentation", text: "1︎"),
        FallbackSample(name: "an arrow in text presentation", text: "↔︎"),
    ]
}

/// Returns whether two fonts draw each of `glyphs` with the same outline and advance, which holds
/// for every font that equals itself and can hold for two fonts with different names.
private func drawTheSame(_ glyphs: [CGGlyph], _ font: CTFont, _ other: CTFont) -> Bool {
    let advances = { (font: CTFont) in
        var advances = [CGSize](repeating: .zero, count: glyphs.count)
        CTFontGetAdvancesForGlyphs(font, .horizontal, glyphs, &advances, glyphs.count)
        return advances
    }
    return advances(font) == advances(other)
        && glyphs.allSatisfy { glyph in
            CTFontCreatePathForGlyph(font, glyph, nil)
                == CTFontCreatePathForGlyph(other, glyph, nil)
        }
}

@Test(
    "Fallback gives each grapheme cluster a font that draws it as TextKit's font fixing does",
    arguments: FallbackSample.all
)
func fallbackPicksTheFontsOfTextKit(sample: FallbackSample) throws {
    let named =
        try sample.font.map { try #require(UIFont(name: $0, size: 17)) }
        ?? UIFont.systemFont(ofSize: 17)
    let cascaded =
        sample.cascade.map { names in
            UIFont(
                descriptor: named.fontDescriptor.addingAttributes([
                    .cascadeList: names.map { UIFontDescriptor(name: $0, size: 17) }
                ]),
                size: 17
            )
        } ?? named
    let regular =
        sample.characterSet.map { characters in
            let limit = [
                UIFontDescriptor.AttributeName.characterSet: CharacterSet(charactersIn: characters)
            ]
            return UIFont(descriptor: cascaded.fontDescriptor.addingAttributes(limit), size: 17)
        } ?? cascaded
    let bold = UIFont.boldSystemFont(ofSize: 17)
    let text = sample.text
    let given = NSMutableAttributedString(string: text, attributes: [.font: regular])
    if let range = sample.bold {
        given.addAttribute(.font, value: bold, range: NSRange(range))
    }
    let fixed = NSMutableAttributedString(attributedString: given)
    fixed.fixAttributes(in: NSRange(location: 0, length: fixed.length))

    let state = try CoreFontState()
    let instances = [try state.add(regular), try state.add(bold)]
    var runs: [CoreFontState.StyleRun] = []
    let whole = NSRange(location: 0, length: given.length)
    given.enumerateAttribute(.font, in: whole) { value, range, _ in
        let utf8 = { (offset: Int) in
            text.utf8.distance(
                from: text.startIndex,
                to: String.Index(utf16Offset: offset, in: text)
            )
        }
        runs.append(
            CoreFontState.StyleRun(
                range: utf8(range.lowerBound)..<utf8(range.upperBound),
                fontInstance: instances[value as? UIFont == bold ? 1 : 0],
                textStyle: 0
            )
        )
    }
    let lineGroups = try state.displayList(
        for: text,
        runs: runs,
        style: CoreFontState.ParagraphStyle(width: .infinity)
    ).lineGroups
    var core: [CGGlyph] = []
    for group in lineGroups {
        for line in group.lines {
            for runIndex in line.runIndices {
                let run = group.run(at: runIndex)
                let font = try #require(state.font(at: run.fontInstance))
                let glyphs = run.glyphIndices.map { group.glyph(at: $0).id }
                let drawn = withoutSelectorGlyphs(
                    run.glyphIndices.map { group.glyph(at: $0) },
                    of: run,
                    in: text,
                    font: font
                )
                for offset in run.textRange {
                    let attribute = fixed.attribute(.font, at: offset, effectiveRange: nil)
                    let expected = try #require(attribute as? UIFont)
                    #expect(
                        drawTheSame(glyphs, font, expected),
                        """
                        UTF-16 offset \(offset) takes \(CTFontCopyPostScriptName(font)), where \
                        TextKit gives \(expected.fontName).
                        """
                    )
                }
                core += drawn
            }
        }
    }
    let line = CTLineCreateWithAttributedString(fixed)
    let coreText = (CTLineGetGlyphRuns(line) as? [CTRun] ?? []).flatMap { run in
        let count = CTRunGetGlyphCount(run)
        var glyphs = [CGGlyph](repeating: 0, count: count)
        CTRunGetGlyphs(run, CFRange(location: 0, length: count), &glyphs)
        return glyphs
    }
    #expect(core == coreText)
}

@Test("A glyph without an advance still has a position at the start of its line")
func glyphWithoutAdvanceHasAPosition() throws {
    let state = try CoreFontState()
    let glyphs = try state.glyphPositions(of: "\u{0315}", in: UIFont.systemFont(ofSize: 17))
    #expect(glyphs.positions == [0])
    #expect(glyphs.width == 0)
}

/// Returns the ids of `glyphs` without the blank glyphs of unlisted variation selectors.
///
/// `glyphs` are the glyphs of `run` of `text` in `font`. Shaping gives a variation selector that
/// the font lists no sequence for a blank glyph after the other glyphs of its cluster, where Core
/// Text draws no glyph for it. A glyph counts as blank when it has neither an outline nor bounds,
/// so a color glyph, which has bounds and no outline, stays.
private func withoutSelectorGlyphs(
    _ glyphs: [LineGroup.Glyph],
    of run: LineGroup.Run,
    in text: String,
    font: CTFont
) -> [CGGlyph] {
    let starts = Set(glyphs.map(\.cluster)).sorted()
    let utf16 = text as NSString
    var seen: Set<UInt16> = []
    return glyphs.compactMap { glyph in
        let first = seen.insert(glyph.cluster).inserted
        let start = run.textRange.lowerBound + Int(glyph.cluster)
        let next = starts.first { $0 > glyph.cluster }
        let end = next.map { run.textRange.lowerBound + Int($0) } ?? run.textRange.upperBound
        let cluster = utf16.substring(with: NSRange(location: start, length: end - start))
        let holdsSelector = cluster.unicodeScalars.contains { $0.properties.isVariationSelector }
        var id = glyph.id
        var bounds = CGRect.zero
        CTFontGetBoundingRectsForGlyphs(font, .horizontal, &id, &bounds, 1)
        let blank = bounds.isEmpty && (CTFontCreatePathForGlyph(font, id, nil)?.isEmpty ?? true)
        return !first && holdsSelector && blank ? nil : glyph.id
    }
}
