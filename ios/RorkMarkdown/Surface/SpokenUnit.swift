import UIKit

/// The text of a unit with formulas as VoiceOver speaks it, with each formula in words.
@MainActor
final class SpokenUnit {
    /// The unit, whose layout holds at least one formula.
    let unit: PlacedUnit

    /// The language of the words that the formulas read in.
    private(set) lazy var language = FormulaAccessibility.Language(of: words)

    /// The text around the formulas, which tells their language.
    private let words: String

    private let characters: NSString

    /// Creates the spoken text of a unit.
    ///
    /// - Parameters:
    ///   - unit: A unit whose layout holds a formula.
    ///   - words: The text of the unit beside its formulas, or that of a unit near it when it has
    ///     no words of its own.
    init(_ unit: PlacedUnit, words: String) {
        self.unit = unit
        self.words = words
        characters = unit.layout.text as NSString
    }

    /// Returns whether a text has words, which tell its language.
    static func hasWords(_ text: String) -> Bool {
        text.unicodeScalars.contains { $0.properties.isAlphabetic }
    }

    /// Returns the text of a range with each formula in words.
    func text(in range: Range<Int>) -> String {
        var text = ""
        var end = range.lowerBound
        for formula in unit.layout.formulas(in: range) {
            text += characters.substring(with: NSRange(end..<max(end, formula.range.lowerBound)))
            text += label(of: formula)
            end = formula.range.upperBound
        }
        text += characters.substring(with: NSRange(end..<max(end, range.upperBound)))
        return text.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Returns the ranges of the formulas and of the runs of text between them, in order.
    ///
    /// A run of only spaces, bullets and the punctuation of a sentence, such as the period after a
    /// formula, has no range, because it would be a stop where VoiceOver says nothing of use.
    func parts() -> [Range<Int>] {
        var parts: [Range<Int>] = []
        var end = 0
        for formula in unit.layout.formulas {
            parts += [run(in: end..<formula.range.lowerBound), formula.range].compactMap(\.self)
            end = formula.range.upperBound
        }
        return parts + [run(in: end..<characters.length)].compactMap(\.self)
    }

    /// Returns a range without the spaces at its ends, or `nil` if VoiceOver would say nothing for
    /// its text.
    private func run(in range: Range<Int>) -> Range<Int>? {
        let spoken = Self.silentCharacters.inverted
        let text = NSRange(range)
        guard
            characters.rangeOfCharacter(from: spoken, options: [], range: text).location
                != NSNotFound
        else {
            return nil
        }
        let visible = CharacterSet.whitespacesAndNewlines.inverted
        let first = characters.rangeOfCharacter(from: visible, options: [], range: text)
        let last = characters.rangeOfCharacter(from: visible, options: .backwards, range: text)
        return first.lowerBound..<last.upperBound
    }

    private static let silentCharacters = CharacterSet.whitespacesAndNewlines
        .union(CharacterSet(charactersIn: "•◦▪\u{FE0E}.,;:!?…()[]\"'“”‘’«»。、，；：！？（）「」\u{200B}"))

    private func label(of formula: LaidOutFormula) -> String {
        let content = formula.content(in: characters)
        let accessibility = try? FormulaAccessibility(
            content: content,
            isDisplay: formula.isDisplay,
            isClosed: formula.isClosed,
            showsSource: formula.showsSource
        )
        return accessibility?.label(in: language) ?? content
    }
}

/// A VoiceOver element for a part of a unit with formulas.
///
/// Its words come from the core when VoiceOver first asks for them, because a reply can hold many
/// formulas and a stream makes its elements again with every change.
final class SpokenUnitElement: UIAccessibilityElement {
    private let spoken: SpokenUnit
    private let range: Range<Int>

    /// The rectangles that the part covers, one for each line, in the coordinates of the view that
    /// holds the element.
    private let rects: [CGRect]

    private lazy var label = spoken.text(in: range)

    /// Creates an element.
    ///
    /// - Parameters:
    ///   - view: The view that shows the unit.
    ///   - spoken: The spoken text of the unit.
    ///   - range: The UTF-16 offsets of the part in the text of the unit.
    ///   - rects: The rectangles that the part covers in the coordinates of `view`.
    init(in view: UIView, spoken: SpokenUnit, range: Range<Int>, rects: [CGRect]) {
        self.spoken = spoken
        self.range = range
        self.rects = rects
        super.init(accessibilityContainer: view)
        accessibilityFrameInContainerSpace = rects.dropFirst()
            .reduce(rects.first ?? .zero) { $0.union($1) }
    }

    override var accessibilityLabel: String? {
        get { label }
        set {}
    }

    /// The language of a formula's words, or `nil` for text, whose language VoiceOver tells.
    override var accessibilityLanguage: String? {
        get {
            spoken.unit.layout.formulas(in: range).first?.range == range
                ? spoken.language.rawValue : nil
        }
        set {}
    }

    override var accessibilityPath: UIBezierPath? {
        get {
            guard rects.count > 1, let view = accessibilityContainer as? UIView else {
                return nil
            }
            let path = UIBezierPath()
            for rect in rects {
                path.append(UIBezierPath(rect: rect))
            }
            return UIAccessibility.convertToScreenCoordinates(path, in: view)
        }
        set {}
    }
}
