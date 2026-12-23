import UIKit

/// What VoiceOver reads for a unit with formulas or images, with each formula in words and each
/// image as its alternative text.
///
/// The view keeps it while the layout of the unit stays the same, so that text that streams in
/// below does not find the frames of the unit's elements again. It does not hold the layout, so a
/// layout that the reply replaces goes even if VoiceOver never asks for elements again.
@MainActor
final class SpokenUnit {
    /// The text of a unit beside its formulas, which tells the language that formulas read in.
    struct Words {
        /// The ``PlacedUnit/serial`` of the unit.
        var serial: UInt64
        var text: String
    }

    /// The unit's own words, or `nil` for a unit without words.
    let ownWords: String?

    /// The unit's own words, or those of a unit near it when it has none.
    var words: Words {
        didSet {
            if words.serial != oldValue.serial {
                language = nil
                elements = nil
            }
        }
    }

    private let formulas: [LaidOutFormula]
    private let images: [LaidOutImage]
    private let headings: [Range<Int>]
    private let characters: NSString
    private var language: FormulaAccessibility.Language?
    private var elements: [SpokenUnitElement]?

    /// Creates what VoiceOver reads for a unit whose layout holds a formula or an image.
    init(_ unit: PlacedUnit) {
        formulas = unit.layout.formulas
        images = unit.layout.images
        headings = unit.layout.headings
        characters = unit.layout.text as NSString
        let text = unit.layout.textBesideFormulas
        ownWords = Self.hasWords(text) ? text : nil
        words = Words(serial: unit.serial, text: ownWords ?? "")
    }

    /// Returns whether a text has words, which tell its language.
    static func hasWords(_ text: String) -> Bool {
        text.unicodeScalars.contains { $0.properties.isAlphabetic }
    }

    /// Returns the elements of the unit, placed where the unit lies in the view.
    ///
    /// A heading is one element, so that the rotor finds it once and VoiceOver reads it whole.
    ///
    /// - Parameters:
    ///   - unit: The unit, as the latest layout places it.
    ///   - view: The view that shows the unit.
    ///   - frame: The area of the unit in the view, which an element of the whole unit covers.
    ///   - openLink: Opens a link's destination.
    /// - Returns: An element for each formula and for each run of text between two of them, and then
    ///   one for each link.
    func elements(
        of unit: PlacedUnit,
        in view: MarkdownSurfaceView,
        frame: CGRect,
        openLink: @escaping (String) -> Void
    ) -> [SpokenUnitElement] {
        let elements = elements ?? makeElements(of: unit.layout, in: view, openLink: openLink)
        self.elements = elements
        for element in elements {
            if let frames = element.frames {
                element.setAreas(view.areas(of: frames, in: unit))
            } else {
                element.setFrame(frame, cards: view.cards(of: unit))
            }
        }
        return elements
    }

    private func makeElements(
        of layout: any UnitLayout,
        in view: UIView,
        openLink: @escaping (String) -> Void
    ) -> [SpokenUnitElement] {
        let parts = parts()
        let frames: [[CGRect]?] = parts.count == 1 ? [nil] : layout.frames(of: parts.map(\.range))
        let elements = zip(parts, frames).map { part, frames in
            let element = SpokenUnitElement(
                in: view,
                spoken: self,
                range: part.range,
                frames: frames
            )
            element.accessibilityTraits = part.isHeading ? .header : .staticText
            return element
        }
        let links = layout.links.filter { !$0.frames.isEmpty }.map { link in
            let element = SpokenUnitElement(
                in: view,
                spoken: self,
                range: link.range,
                frames: link.frames
            )
            element.accessibilityTraits = .link
            element.destination = link.destination
            element.activate = { openLink(link.destination) }
            return element
        }
        return elements + links
    }

    /// Returns the text of a range with each formula in words and each image as its alternative
    /// text, with a space where the words of a formula would run into a word beside them.
    func text(in range: Range<Int>) -> String {
        var text = ""
        func append(_ part: String) {
            if let last = text.last, let first = part.first,
                last.isLetter || last.isNumber, first.isLetter || first.isNumber
            {
                text += " "
            }
            text += part
        }
        var end = range.lowerBound
        for formula in formulas.touching(range) {
            append(describedText(in: end..<max(end, formula.range.lowerBound)))
            append(label(of: formula))
            end = formula.range.upperBound
        }
        append(describedText(in: end..<max(end, range.upperBound)))
        return text.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private func describedText(in range: Range<Int>) -> String {
        images.describedText(in: range, of: characters)
    }

    /// Returns the language of the words of a formula, or `nil` for a range that is not one formula,
    /// whose language VoiceOver tells.
    func language(of range: Range<Int>) -> String? {
        formulas.touching(range).first?.range == range ? formulaLanguage().rawValue : nil
    }

    private func formulaLanguage() -> FormulaAccessibility.Language {
        let language = language ?? FormulaAccessibility.Language(of: words.text)
        self.language = language
        return language
    }

    /// Returns the ranges of the headings, of the formulas outside them and of the runs of text
    /// between them, in order.
    ///
    /// A run of only spaces, bullets and the punctuation of a sentence, such as the period after a
    /// formula, has no range, because it would be a stop where VoiceOver says nothing of use. A run
    /// of images has none either, because each image has an element of its own. A heading of only
    /// images keeps its range, so that the rotor finds it.
    private func parts() -> [(range: Range<Int>, isHeading: Bool)] {
        var parts: [(range: Range<Int>, isHeading: Bool)] = []
        var end = 0
        func append(_ range: Range<Int>, isHeading: Bool = false) {
            if let range = run(in: range) ?? (isHeading && !text(in: range).isEmpty ? range : nil) {
                parts.append((range, isHeading))
            }
            end = range.upperBound
        }
        var headings = headings[...]
        for formula in formulas {
            while let heading = headings.first, heading.lowerBound <= formula.range.lowerBound {
                append(end..<heading.lowerBound)
                append(heading, isHeading: true)
                headings.removeFirst()
            }
            guard formula.range.lowerBound >= end else {
                continue
            }
            append(end..<formula.range.lowerBound)
            parts.append((formula.range, false))
            end = formula.range.upperBound
        }
        for heading in headings {
            append(end..<heading.lowerBound)
            append(heading, isHeading: true)
        }
        append(end..<characters.length)
        return parts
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
        .union(
            CharacterSet(charactersIn: "•◦▪\u{FE0E}.,;:!?…()[]\"'“”‘’«»。、，；：！？（）「」\u{200B}\u{FFFC}")
        )

    private func label(of formula: LaidOutFormula) -> String {
        let content = formula.content(in: characters)
        let accessibility = try? FormulaAccessibility(
            content: content,
            isDisplay: formula.isDisplay,
            isClosed: formula.isClosed,
            showsSource: formula.showsSource
        )
        return accessibility?.label(in: formulaLanguage()) ?? content
    }
}

/// A VoiceOver element for a part of a unit with formulas or images.
///
/// Its words come from the core when VoiceOver first asks for them, because a reply can hold many
/// formulas.
final class SpokenUnitElement: CardContentElement {
    /// Opens the link that the element stands for, or `nil` for text.
    var activate: (() -> Void)?

    /// The destination of the link that the element stands for, or `nil` for text.
    ///
    /// VoiceOver reads it for a link without words, such as one around an image without
    /// alternative text.
    var destination: String?

    /// What VoiceOver reads for the unit, which holds the element while the view shows the unit.
    private weak var spoken: SpokenUnit?

    private let range: Range<Int>

    /// The rectangles that the part covers, one for each line, in the coordinates of the unit, or
    /// `nil` for the whole unit.
    let frames: [CGRect]?

    private lazy var label: String? = {
        guard let text = spoken?.text(in: range), !text.isEmpty else {
            return destination
        }
        return text
    }()

    /// Creates an element.
    ///
    /// - Parameters:
    ///   - view: The view that shows the unit.
    ///   - spoken: What VoiceOver reads for the unit.
    ///   - range: The UTF-16 offsets of the part in the text of the unit.
    ///   - frames: The rectangles that the part covers in the coordinates of the unit, or `nil` for
    ///     the whole unit.
    init(in view: UIView, spoken: SpokenUnit, range: Range<Int>, frames: [CGRect]?) {
        self.spoken = spoken
        self.range = range
        self.frames = frames
        super.init(accessibilityContainer: view)
    }

    override var accessibilityLabel: String? {
        get { label }
        set {}
    }

    override var accessibilityLanguage: String? {
        get { spoken?.language(of: range) }
        set {}
    }

    override var accessibilityPath: UIBezierPath? {
        get {
            guard areas.count > 1,
                let surface = accessibilityContainer as? MarkdownSurfaceView
            else {
                return nil
            }
            let path = UIBezierPath()
            for area in areas {
                path.append(UIBezierPath(rect: surface.shownFrame(of: area)))
            }
            return UIAccessibility.convertToScreenCoordinates(path, in: surface)
        }
        set {}
    }

    override func accessibilityActivate() -> Bool {
        activate?()
        return activate != nil
    }
}
