import UIKit

/// What VoiceOver reads for a unit of text, with each formula in words and each image as its
/// alternative text.
///
/// The view keeps it while the reply has the unit. Each new layout of the unit replaces what the
/// elements read and where they lie, but not the elements, so that VoiceOver keeps its place while
/// the text around it or the text itself changes. It does not hold the layout, so a layout that the
/// reply replaces goes even if VoiceOver never asks for elements again.
@MainActor
final class SpokenUnit {
    /// The text of a unit beside its formulas, which tells the language that formulas read in.
    struct Words {
        /// The ``PlacedUnit/serial`` of the unit.
        var serial: UInt64
        var text: String
    }

    /// A part of the unit's text that VoiceOver reads as one element.
    private struct Part {
        /// The UTF-16 offsets of the part in the text of the unit.
        var range: Range<Int>
        var isHeading = false

        /// Whether the part shares none of its lines with a formula or with another part.
        var fillsLines = false

        /// Whether the task that the part starts is done, or `nil` for any other part.
        var isChecked: Bool?
    }

    /// The unit's own words, or `nil` for a unit without words.
    private(set) var ownWords: String?

    /// The unit's own words, or those of a unit near it when it has none.
    var words: Words {
        didSet {
            if words.serial != oldValue.serial {
                forgetLabels()
            }
        }
    }

    /// Whether the unit holds a formula, which reads in the language of the words around it.
    var hasFormulas: Bool { !formulas.isEmpty }

    /// The ``PlacedUnit/serial`` of the layout that the elements read.
    private var serial: UInt64
    private var formulas: [LaidOutFormula] = []
    private var images: [LaidOutImage] = []
    private var headings: [Range<Int>] = []
    private var listItems: [ListItemSpan] = []
    private var characters: NSString = ""
    private var language: FormulaAccessibility.Language?
    private var textElements: [SpokenUnitElement] = []
    private var linkElements: [SpokenUnitElement] = []

    /// Creates what VoiceOver reads for a unit in a view.
    init(_ unit: PlacedUnit, in view: MarkdownSurfaceView) {
        serial = unit.serial
        words = Words(serial: unit.serial, text: "")
        read(unit, in: view)
    }

    /// Returns whether a text has words, which tell its language.
    static func hasWords(_ text: String) -> Bool {
        text.unicodeScalars.contains { $0.properties.isAlphabetic }
    }

    /// Takes the latest layout of the unit if it has changed.
    func update(_ unit: PlacedUnit, in view: MarkdownSurfaceView) {
        if unit.serial != serial {
            read(unit, in: view)
        }
    }

    /// Returns the elements of the unit, placed where the unit lies in the view.
    ///
    /// A heading and an item of a list are one element each, so that the rotor finds a heading once
    /// and VoiceOver reads both whole.
    ///
    /// - Parameters:
    ///   - unit: The unit, as the latest layout places it.
    ///   - view: The view that shows the unit.
    ///   - frame: The area of the unit in the view, which an element of the whole unit covers.
    /// - Returns: An element for each formula and for each run of text between two of them, and then
    ///   one for each link.
    func elements(
        of unit: PlacedUnit,
        in view: MarkdownSurfaceView,
        frame: CGRect
    ) -> [SpokenUnitElement] {
        let elements = textElements + linkElements
        for element in elements {
            switch element.place {
            case .unit:
                element.setFrame(frame, cards: view.cards(of: unit))
            case let .lines(heights):
                var lines = frame
                lines.origin.y = unit.top + heights.lowerBound
                lines.size.height = heights.upperBound - heights.lowerBound
                element.setFrame(lines, cards: [])
            case let .rectangles(rects):
                element.setAreas(view.areas(of: rects, in: unit))
            }
        }
        return elements
    }

    private func read(_ unit: PlacedUnit, in view: MarkdownSurfaceView) {
        let layout = unit.layout
        serial = unit.serial
        formulas = layout.formulas
        images = layout.images
        listItems = layout.listItems
        characters = layout.text as NSString
        headings =
            unit.isHeading && layout.headings.isEmpty ? [0..<characters.length] : layout.headings
        let text = layout.textBesideFormulas
        ownWords = Self.hasWords(text) ? text : nil
        words = Words(serial: serial, text: ownWords ?? "")
        let parts = parts()
        textElements = resized(textElements, to: parts.count, in: view)
        for (element, (part, place)) in zip(textElements, zip(parts, places(of: parts, in: layout)))
        {
            element.show(
                part.range,
                at: place,
                traits: part.isHeading ? .header : .staticText,
                isChecked: part.isChecked
            )
        }
        let links = layout.links.filter { !$0.frames.isEmpty }
        linkElements = resized(linkElements, to: links.count, in: view)
        for (element, link) in zip(linkElements, links) {
            element.show(
                link.range,
                at: .rectangles(link.frames),
                traits: .link,
                destination: link.destination
            )
        }
    }

    /// Returns where the parts of a layout's text lie.
    ///
    /// Only a part that shares a line needs its rectangles, which take the core far longer than the
    /// heights of lines.
    private func places(of parts: [Part], in layout: any UnitLayout) -> [SpokenUnitElement.Place] {
        guard parts.count > 1 else {
            return parts.map { _ in .unit }
        }
        var rectangles = layout.frames(of: parts.filter { !$0.fillsLines }.map(\.range))[...]
        return parts.map { part in
            guard part.fillsLines else {
                return .rectangles(rectangles.removeFirst())
            }
            let first = line(holding: part.range.lowerBound, in: layout)
            let last = line(holding: part.range.upperBound - 1, in: layout)
            return .lines(layout.lines[first].bounds.minY..<layout.lines[last].bounds.maxY)
        }
    }

    private func line(holding offset: Int, in layout: any UnitLayout) -> Int {
        max(0, layout.lines.indices.partitioningIndex { layout.start(ofLine: $0) > offset } - 1)
    }

    /// Returns the first elements of a list and new ones after them up to a count.
    ///
    /// The unit lets go of the elements past the count, so that they read nothing.
    private func resized(
        _ elements: [SpokenUnitElement],
        to count: Int,
        in view: MarkdownSurfaceView
    ) -> [SpokenUnitElement] {
        elements.dropFirst(count).forEach { $0.retire() }
        return elements.prefix(count)
            + (0..<max(0, count - elements.count)).map { _ in
                SpokenUnitElement(in: view, spoken: self)
            }
    }

    private func forgetLabels() {
        language = nil
        for element in textElements + linkElements {
            element.forgetLabel()
        }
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
        formulas.touching(range).first?.range == range ? spokenLanguage().rawValue : nil
    }

    /// Returns what VoiceOver says after the text of a task, in the language of the unit's words.
    func state(ofTaskThatIsDone isDone: Bool) -> String {
        switch spokenLanguage() {
        case .english: isDone ? "checked" : "not checked"
        case .russian: isDone ? "отмечено" : "не отмечено"
        }
    }

    private func spokenLanguage() -> FormulaAccessibility.Language {
        let language = language ?? FormulaAccessibility.Language(of: words.text)
        self.language = language
        return language
    }

    /// Returns the headings, the formulas outside them and the runs of text between them, in order.
    ///
    /// A run ends where another list item starts.
    ///
    /// In a unit with formulas or images, a run of only spaces, bullets and the punctuation of a
    /// sentence, such as the period after a formula, is no part, because it would be a stop where
    /// VoiceOver says nothing of use. A run of images is none either, because each image has an
    /// element of its own. A heading of only images is a part, so that the rotor finds it.
    private func parts() -> [Part] {
        var parts: [Part] = []
        var headings = headings[...]
        var formulas = formulas[...]
        var start = 0
        var isChecked: Bool?
        for item in listItems {
            appendParts(of: start..<item.location, isChecked: isChecked)
            start = item.location
            isChecked = item.isChecked
        }
        appendParts(of: start..<characters.length, isChecked: isChecked)
        return parts

        func appendParts(of section: Range<Int>, isChecked: Bool?) {
            let first = parts.count
            var end = section.lowerBound
            var followsFormula = false
            func appendText(upTo limit: Int, fillsLines: Bool) {
                if let range = run(in: end..<max(end, limit)) {
                    parts.append(Part(range: range, fillsLines: fillsLines && !followsFormula))
                }
                end = max(end, limit)
            }
            func appendHeadings(upTo limit: Int) {
                while let heading = headings.first, heading.lowerBound <= limit,
                    heading.lowerBound < section.upperBound
                {
                    headings.removeFirst()
                    appendText(upTo: heading.lowerBound, fillsLines: true)
                    if let range = run(in: heading) ?? (text(in: heading).isEmpty ? nil : heading) {
                        let holdsFormula = !self.formulas.touching(heading).isEmpty
                        parts.append(Part(range: range, isHeading: true, fillsLines: !holdsFormula))
                    }
                    end = heading.upperBound
                    followsFormula = false
                }
            }
            while let formula = formulas.first, formula.range.lowerBound < section.upperBound {
                formulas.removeFirst()
                appendHeadings(upTo: formula.range.lowerBound)
                guard formula.range.lowerBound >= end else {
                    continue
                }
                appendText(upTo: formula.range.lowerBound, fillsLines: false)
                parts.append(Part(range: formula.range))
                end = formula.range.upperBound
                followsFormula = true
            }
            appendHeadings(upTo: section.upperBound)
            appendText(upTo: section.upperBound, fillsLines: true)
            if first < parts.count {
                parts[first].isChecked = isChecked
            }
        }
    }

    /// Returns a range without the spaces at its ends, or `nil` if VoiceOver would say nothing for
    /// its text.
    private func run(in range: Range<Int>) -> Range<Int>? {
        let visible = CharacterSet.whitespacesAndNewlines.inverted
        let spoken =
            formulas.isEmpty && images.isEmpty ? visible : Self.silentCharacters.inverted
        let text = NSRange(range)
        guard
            characters.rangeOfCharacter(from: spoken, options: [], range: text).location
                != NSNotFound
        else {
            return nil
        }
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
        return accessibility?.label(in: spokenLanguage()) ?? content
    }
}

/// A VoiceOver element for a part of a unit's text or for a link in it.
///
/// Its words come from the core when VoiceOver first asks for them, because a reply can hold many
/// formulas. An element of a unit or a part that is gone reads nothing and opens nothing.
final class SpokenUnitElement: CardContentElement {
    /// Where a part lies in its unit.
    enum Place {
        /// The part is the whole text of the unit.
        case unit

        /// The part fills the lines between two distances in points from the top of the unit.
        case lines(Range<CGFloat>)

        /// The part covers these rectangles, one for each line, in the coordinates of the unit.
        case rectangles([CGRect])
    }

    /// Where the part lies.
    private(set) var place = Place.unit

    /// The destination of the link that the element stands for, or `nil` for text.
    ///
    /// VoiceOver reads it for a link without words, such as one around an image without
    /// alternative text.
    private var destination: String?

    /// What VoiceOver reads for the unit, which holds the element while the unit has the part.
    private weak var spoken: SpokenUnit?

    /// The UTF-16 offsets of the part in the text of the unit.
    private var range = 0..<0

    /// Whether the task that the part starts is done, or `nil` for any other part.
    private var isChecked: Bool?

    /// The words of the part once VoiceOver has asked for them.
    private var label: String?

    /// Creates an element of a unit that a view shows.
    init(in view: MarkdownSurfaceView, spoken: SpokenUnit) {
        self.spoken = spoken
        super.init(accessibilityContainer: view)
    }

    /// Gives the element the part of the unit's text that it reads.
    func show(
        _ range: Range<Int>,
        at place: Place,
        traits: UIAccessibilityTraits,
        isChecked: Bool? = nil,
        destination: String? = nil
    ) {
        self.range = range
        self.place = place
        self.isChecked = isChecked
        self.destination = destination
        accessibilityTraits = traits
        label = nil
    }

    /// Lets go of the unit, because its text no longer has the part.
    func retire() {
        spoken = nil
        label = nil
    }

    /// Asks for the words of the part again when VoiceOver next reads it.
    func forgetLabel() {
        label = nil
    }

    override var accessibilityLabel: String? {
        get {
            guard let spoken else {
                return nil
            }
            if label == nil {
                let text = spoken.text(in: range)
                label = text.isEmpty ? destination : text
            }
            return label
        }
        set {}
    }

    override var accessibilityValue: String? {
        get { isChecked.flatMap { spoken?.state(ofTaskThatIsDone: $0) } }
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
        guard let destination, spoken != nil, let surface else {
            return false
        }
        surface.onOpenLink?(destination)
        return true
    }
}
