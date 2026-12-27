import UIKit

/// Names a link of a text by what it opens.
///
/// The place of a link in its text can change, because a definition at the end of a document turns
/// earlier text into a link.
struct LinkName: Hashable {
    let destination: String

    /// The number of links before this one in the text that open the same destination.
    let position: Int

    /// Returns the names of the links of a text, which come in the order of the text.
    static func names(of links: [LinkArea]) -> [LinkName] {
        var positions: [String: Int] = [:]
        return links.map { link in
            let position = positions[link.destination, default: 0]
            positions[link.destination] = position + 1
            return LinkName(destination: link.destination, position: position)
        }
    }
}

/// What VoiceOver reads for a fragment of text, with each formula in words and each image as its
/// alternative text.
///
/// The view keeps it while the document has the fragment. Each new layout of the fragment replaces
/// what the elements read and where they lie, but not the elements, so that VoiceOver keeps its
/// place while the text around it or the text itself changes. It does not hold the layout, so a
/// layout that the document replaces goes even if VoiceOver never asks for elements again.
@MainActor
final class FragmentAccessibility {
    /// The text of some fragments beside their formulas, which tells the language that formulas
    /// read in.
    struct Words {
        /// The ``PlacedFragment/serial`` of each fragment.
        var serials: [UInt64]
        var text: String
    }

    /// What VoiceOver says about a part of a text after its words, which the reader sees as a box,
    /// an indent or a rule.
    struct Description {
        /// The task that the part starts, or `nil` for any other part.
        var task: TaskBoxSpan?

        /// The number of lists around the item that the part starts, or `nil` for any other part
        /// and for an item of a list that no other list holds.
        var listLevel: Int?

        /// Whether the part starts a quote.
        var startsQuote = false
    }

    /// A part of the fragment's text that VoiceOver reads as one element.
    private struct Part {
        /// The UTF-16 offsets of the part in the text of the fragment.
        var range: Range<Int>

        /// The UTF-16 offsets of the heading, or of all text of the list item, the quote or the
        /// paragraph that the part belongs to.
        ///
        /// The parts around a formula are pieces of a sentence, so the reader copies all of them. A
        /// list item keeps its marker, and a task keeps the tab after its box.
        var paragraph = 0..<0

        /// The level of the heading that the part is, or `nil` for any other part.
        var headingLevel: Int?

        /// Whether the part shares none of its lines with a formula or with another part.
        var fillsLines = false

        var description = Description()
    }

    /// The fragment's own words, or `nil` for a fragment without words.
    private(set) var ownWords: Words?

    /// The fragment's own words, or those of fragments near it when it has none, or `nil` in a
    /// document without words.
    var words: Words? {
        didSet {
            if words?.serials != oldValue?.serials {
                forgetLabels()
            }
        }
    }

    /// Whether the fragment holds a formula, which reads in the language of the words around it.
    var hasFormulas: Bool { !text.formulas.isEmpty }

    /// Whether the fragment holds a task, which says whether it is done.
    var hasTasks: Bool { !tasks.isEmpty }

    /// The name of the fragment in the document.
    private(set) var id: LayoutFragmentID

    /// The ``PlacedFragment/serial`` of the layout that the elements read.
    private var serial: UInt64
    private var text: AccessibilityText
    private var characters: NSString
    private var headings: [HeadingSpan] = []
    private var tasks: [TaskBoxSpan] = []
    private var listItemStarts: [ListItemStart] = []
    private var quotedText: [QuotedText] = []
    private var language: FormulaAccessibility.Language?
    private var textElements: [FragmentAccessibilityElement] = []

    /// The element of the first part that the latest layout no longer has.
    private var spareElement: FragmentAccessibilityElement?
    private var linkNames: [LinkName] = []
    private var linkRanges: [Range<Int>] = []
    private var linkElements: [LinkName: FragmentAccessibilityElement] = [:]

    /// Creates what VoiceOver reads for a fragment in a view.
    ///
    /// - Parameters:
    ///   - fragment: The fragment.
    ///   - view: The view that shows the fragment.
    ///   - earlier: The fragment that held the first part of this one before, or `nil` for a
    ///     fragment whose text is new. The element of that part moves to this fragment.
    init(
        _ fragment: PlacedFragment,
        in view: MarkdownSurfaceView,
        splitFrom earlier: FragmentAccessibility? = nil
    ) {
        id = fragment.id
        serial = fragment.serial
        text = AccessibilityText(fragment.layout)
        characters = fragment.layout.text as NSString
        if let element = earlier?.spareElement {
            earlier?.spareElement = nil
            element.move(to: self)
            textElements = [element]
        }
        read(fragment, in: view)
    }

    /// Returns whether a text has words, which tell its language.
    static func hasWords(_ text: String) -> Bool {
        text.unicodeScalars.contains { $0.properties.isAlphabetic }
    }

    /// Takes the latest layout of the fragment if it has changed.
    func update(_ fragment: PlacedFragment, in view: MarkdownSurfaceView) {
        if fragment.serial != serial {
            read(fragment, in: view)
        }
    }

    /// Returns the elements of the fragment, placed where the fragment lies in the view.
    ///
    /// A heading is one element, so that the rotor finds it once and VoiceOver reads it whole. The
    /// text of a list item is one element up to a formula, a heading, a quote or a nested list in it.
    ///
    /// - Parameters:
    ///   - fragment: The fragment, as the latest layout places it.
    ///   - view: The view that shows the fragment.
    ///   - frame: The area of the fragment in the view, which an element of the whole fragment
    ///     covers.
    /// - Returns: The elements of the text in its order, and then one for each link.
    func elements(
        of fragment: PlacedFragment,
        in view: MarkdownSurfaceView,
        frame: CGRect
    ) -> [FragmentAccessibilityElement] {
        let elements = textElements + linkNames.compactMap { linkElements[$0] }
        for element in elements {
            switch element.place {
            case .fragment:
                element.setFrame(frame, cards: view.cards(of: fragment))
            case let .lines(heights):
                var lines = frame
                lines.origin.y = fragment.top + heights.lowerBound
                lines.size.height = heights.upperBound - heights.lowerBound
                element.setFrame(lines, cards: [])
            case let .rectangles(rects):
                element.setAreas(view.areas(of: rects, in: fragment))
            }
        }
        return elements
    }

    private func read(_ fragment: PlacedFragment, in view: MarkdownSurfaceView) {
        let layout = fragment.layout
        id = fragment.id
        serial = fragment.serial
        text = AccessibilityText(layout)
        characters = layout.text as NSString
        tasks = layout.tasks
        listItemStarts = layout.listItemStarts
        quotedText = layout.quotedText
        headings = layout.headings
        if headings.isEmpty, let level = fragment.headingLevel {
            headings = [HeadingSpan(range: 0..<text.length, level: level)]
        }
        let plainText = layout.textBesideFormulas
        ownWords =
            Self.hasWords(plainText) ? Words(serials: [fragment.serial], text: plainText) : nil
        let parts = parts()
        spareElement = textElements.dropFirst(parts.count).first
        textElements.dropFirst(parts.count).forEach { $0.retire() }
        textElements =
            textElements.prefix(parts.count)
            + (0..<max(0, parts.count - textElements.count)).map { _ in
                FragmentAccessibilityElement(in: view, accessibility: self)
            }
        for (element, (part, place)) in zip(textElements, zip(parts, places(of: parts, in: layout)))
        {
            element.show(
                part.range,
                of: fragment.isMarker ? nil : part.paragraph,
                at: place,
                traits: part.headingLevel == nil ? .staticText : .header,
                headingLevel: part.headingLevel,
                description: part.description
            )
        }
        let links = layout.links.filter { !$0.frames.isEmpty }
        linkNames = LinkName.names(of: links)
        linkRanges = links.map(\.range)
        var linksThatAreGone = linkElements
        linkElements = [:]
        for (name, link) in zip(linkNames, links) {
            let element =
                linksThatAreGone.removeValue(forKey: name)
                ?? FragmentAccessibilityElement(in: view, accessibility: self)
            linkElements[name] = element
            element.show(
                link.range,
                of: nil,
                at: .rectangles(link.frames),
                traits: holdsOnlyImages(link.range) ? [.link, .image] : .link,
                destination: link.destination
            )
        }
        linksThatAreGone.values.forEach { $0.retire() }
    }

    /// Returns where the parts of a layout's text lie.
    ///
    /// Only a part that shares a line needs its rectangles, which take the core far longer than the
    /// heights of lines.
    private func places(of parts: [Part], in layout: any LayoutFragment)
        -> [FragmentAccessibilityElement.Place]
    {
        guard parts.count > 1 else {
            return parts.map { _ in .fragment }
        }
        var rectangles = layout.frames(of: parts.filter { !$0.fillsLines }.map(\.range))[...]
        return parts.map { part in
            guard part.fillsLines else {
                return .rectangles(rectangles.removeFirst())
            }
            let first = line(holding: part.range.lowerBound, in: layout)
            let last = line(
                holding: max(part.range.lowerBound, part.range.upperBound - 1),
                in: layout
            )
            let top = layout.heights(ofLine: first).lowerBound
            return .lines(top..<max(top, layout.heights(ofLine: last).upperBound))
        }
    }

    private func line(holding offset: Int, in layout: any LayoutFragment) -> Int {
        max(0, layout.lines.indices.partitioningIndex { layout.start(ofLine: $0) > offset } - 1)
    }

    private func forgetLabels() {
        language = nil
        textElements.forEach { $0.forgetLabel() }
        linkElements.values.forEach { $0.forgetLabel() }
    }

    /// Returns what VoiceOver reads for a range of the fragment's text.
    func words(in range: Range<Int>) -> String {
        text.words(in: range, formulaLanguage: formulaLanguage)
    }

    /// Returns the language of the words of a formula, or `nil` for a range that is not one formula,
    /// whose language VoiceOver tells.
    func language(of range: Range<Int>) -> String? {
        text.isFormula(range) ? formulaLanguage().rawValue : nil
    }

    private func formulaLanguage() -> FormulaAccessibility.Language {
        let language = language ?? FormulaAccessibility.Language(of: words?.text ?? "")
        self.language = language
        return language
    }

    /// Returns whether the element of a link reads an image, which then needs none of its own.
    func isInLink(_ image: ImageAttachment) -> Bool {
        let index = linkRanges.partitioningIndex { $0.upperBound > image.offset }
        return linkRanges.indices.contains(index) && linkRanges[index].contains(image.offset)
    }

    private func holdsOnlyImages(_ range: Range<Int>) -> Bool {
        !text.images.within(range).isEmpty
            && characters.rangeOfCharacter(
                from: Self.imagesAndSpaces.inverted,
                options: [],
                range: NSRange(range)
            ).location == NSNotFound
    }

    /// Returns the runs of the text between the places where a list item or a quote starts or ends,
    /// each with what VoiceOver says about its start apart from the state of a task.
    private func sections() -> [(range: Range<Int>, description: Description)] {
        var descriptions = [0: Description()]
        for item in listItemStarts {
            descriptions[item.location, default: Description()].listLevel =
                item.level.flatMap { $0 > 1 ? $0 : nil }
        }
        for quote in quotedText {
            if quote.isStart {
                descriptions[quote.range.lowerBound, default: Description()].startsQuote = true
            }
            descriptions[quote.range.upperBound] =
                descriptions[quote.range.upperBound] ?? Description()
        }
        let starts = descriptions.sorted { $0.key < $1.key }
        let ends = starts.dropFirst().map(\.key) + [text.length]
        return zip(starts, ends).map { start, end in
            (range: start.key..<max(start.key, end), description: start.value)
        }
    }

    /// Returns the headings, the formulas outside them and the runs of text between them, in order.
    ///
    /// A run ends where another list item or a quote starts and where a quote ends. The first part
    /// of a nested item says its level, and that of a quote says that the quote starts. The first
    /// part of a task says whether it is done. A task or a quote without text has an empty part for
    /// that. A task that starts with a nested list has its box beside the first item there, which
    /// says so unless it is a task itself.
    ///
    /// In a fragment with formulas or images, a run of only spaces, bullets and the punctuation of
    /// a sentence, such as the period after a formula, is no part, because it would be a stop where
    /// VoiceOver says nothing of use. A run of images is none either, because each image has an
    /// element of its own. A heading of only images is a part, so that the rotor finds it.
    private func parts() -> [Part] {
        var parts: [Part] = []
        var headings = headings[...]
        var formulas = text.formulas[...]
        var tasks = tasks[...]
        for (section, description) in sections() {
            var description = description
            description.task = tasks.prefix { $0.location < section.upperBound }.last
            tasks = tasks.drop { $0.location < section.upperBound }
            appendParts(of: section, description: description)
        }
        return parts

        func appendParts(of section: Range<Int>, description: Description) {
            let first = parts.count
            var end = section.lowerBound
            var followsFormula = false
            var paragraph = (start: section.lowerBound, firstPart: first)
            func endParagraph(at limit: Int) {
                let range = trimming(
                    .newlines,
                    from: paragraph.start..<max(paragraph.start, limit)
                )
                for index in paragraph.firstPart..<parts.count {
                    parts[index].paragraph = range
                }
            }
            func appendText(upTo limit: Int, fillsLines: Bool) {
                if let range = run(in: end..<max(end, limit)) {
                    parts.append(Part(range: range, fillsLines: fillsLines && !followsFormula))
                }
                end = max(end, limit)
            }
            func appendHeadings(upTo limit: Int) {
                while let heading = headings.first, heading.range.lowerBound <= limit,
                    heading.range.lowerBound < section.upperBound
                {
                    headings.removeFirst()
                    appendText(upTo: heading.range.lowerBound, fillsLines: true)
                    endParagraph(at: heading.range.lowerBound)
                    if let range = run(in: heading.range)
                        ?? (words(in: heading.range).isEmpty ? nil : heading.range)
                    {
                        parts.append(
                            Part(
                                range: range,
                                paragraph: heading.range,
                                headingLevel: heading.level,
                                fillsLines: text.formulas.touching(heading.range).isEmpty
                            )
                        )
                    }
                    end = heading.range.upperBound
                    followsFormula = false
                    paragraph = (end, parts.count)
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
            if description.task != nil || description.startsQuote, first == parts.count {
                parts.append(Part(range: section.lowerBound..<section.lowerBound, fillsLines: true))
            }
            endParagraph(at: section.upperBound)
            if first < parts.count {
                parts[first].description = description
            }
        }
    }

    /// Returns a range without the spaces at its ends, or `nil` if VoiceOver would say nothing for
    /// its text.
    private func run(in range: Range<Int>) -> Range<Int>? {
        let isPlainText = text.formulas.isEmpty && text.images.isEmpty
        let silent = isPlainText ? .whitespacesAndNewlines : Self.silentCharacters
        let spoken = characters.rangeOfCharacter(
            from: silent.inverted,
            options: [],
            range: NSRange(range)
        )
        return spoken.location == NSNotFound
            ? nil : trimming(.whitespacesAndNewlines, from: range)
    }

    /// Returns a range without the given characters at its ends, which is empty for a text of only
    /// such characters.
    private func trimming(_ ends: CharacterSet, from range: Range<Int>) -> Range<Int> {
        let kept = ends.inverted
        let first = characters.rangeOfCharacter(from: kept, range: NSRange(range))
        guard first.location != NSNotFound else {
            return range.lowerBound..<range.lowerBound
        }
        let last = characters.rangeOfCharacter(
            from: kept,
            options: .backwards,
            range: NSRange(range)
        )
        return first.lowerBound..<last.upperBound
    }

    private static let imagesAndSpaces = CharacterSet.whitespacesAndNewlines
        .union(CharacterSet(charactersIn: "\u{FFFC}"))

    private static let silentCharacters = CharacterSet.whitespacesAndNewlines
        .union(
            CharacterSet(charactersIn: "•◦▪\u{FE0E}.,;:!?…()[]\"'“”‘’«»。、，；：！？（）「」\u{200B}\u{FFFC}")
        )
}

/// A VoiceOver element for a part of a fragment's text or for a link in it.
///
/// Its words come from the core when VoiceOver first asks for them, because a document can hold
/// many formulas. An element of a fragment or a part that is gone reads nothing and opens nothing.
final class FragmentAccessibilityElement: CardContentAccessibilityElement {
    /// Where a part lies in its fragment.
    enum Place {
        /// The part is the whole text of the fragment.
        case fragment

        /// The part fills the lines between two distances in points from the top of the fragment.
        case lines(Range<CGFloat>)

        /// The part covers these rectangles, one for each line, in the coordinates of the fragment.
        case rectangles([CGRect])
    }

    /// Where the part lies.
    private(set) var place = Place.fragment

    /// The destination of the link that the element stands for, or `nil` for text.
    ///
    /// VoiceOver reads it for a link without words, such as one around an image without
    /// alternative text.
    private var destination: String?

    /// What VoiceOver reads for the fragment, which holds the element while the fragment has the
    /// part.
    private weak var accessibility: FragmentAccessibility?

    /// The UTF-16 offsets of the part in the text of the fragment.
    private var range = 0..<0

    /// The UTF-16 offsets of the paragraph that the part belongs to, or `nil` for a link and for a
    /// marker beside a card.
    private var paragraph: Range<Int>?

    /// The level of the heading that the part is, or `nil` for any other part.
    private var headingLevel: Int?

    /// What VoiceOver says about the part after its words.
    private var accessibilityDescription = FragmentAccessibility.Description()

    /// The words of the part once VoiceOver has asked for them.
    private var label: String?

    /// Creates an element of a fragment that a view shows.
    init(in view: MarkdownSurfaceView, accessibility: FragmentAccessibility) {
        self.accessibility = accessibility
        super.init(accessibilityContainer: view)
    }

    /// Gives the element the part of the fragment's text that it reads, and the paragraph around
    /// it.
    func show(
        _ range: Range<Int>,
        of paragraph: Range<Int>?,
        at place: Place,
        traits: UIAccessibilityTraits,
        headingLevel: Int? = nil,
        description: FragmentAccessibility.Description = FragmentAccessibility.Description(),
        destination: String? = nil
    ) {
        self.range = range
        self.paragraph = paragraph
        self.place = place
        self.headingLevel = headingLevel
        accessibilityDescription = description
        self.destination = destination
        accessibilityTraits = traits
        label = nil
    }

    /// Makes the element read a part of another fragment.
    func move(to accessibility: FragmentAccessibility) {
        self.accessibility = accessibility
    }

    /// Lets go of the fragment, because its text no longer has the part.
    func retire() {
        accessibility = nil
        label = nil
    }

    /// Asks for the words of the part again when VoiceOver next reads it.
    func forgetLabel() {
        label = nil
    }

    /// The whole paragraph, heading, list item or quote that the part belongs to, or the whole block
    /// of code, math or HTML.
    override var textRange: DocumentTextRange? {
        guard let accessibility, let paragraph else {
            return nil
        }
        return surface?.layout?.wholeText(around: paragraph, in: accessibility.id)
    }

    override var accessibilityLabel: String? {
        get {
            takeLatestText()
            guard let accessibility else {
                return nil
            }
            if label == nil {
                let words = accessibility.words(in: range)
                label = words.isEmpty ? destination : words
            }
            return label
        }
        set {}
    }

    /// The words of a heading with its level, which VoiceOver says in its own language.
    override var accessibilityAttributedLabel: NSAttributedString? {
        get {
            guard let label = accessibilityLabel, let headingLevel else {
                return super.accessibilityAttributedLabel
            }
            return NSAttributedString(
                string: label,
                attributes: [.accessibilityTextHeadingLevel: headingLevel]
            )
        }
        set {}
    }

    override var accessibilityValue: String? {
        get {
            takeLatestText()
            guard accessibility != nil, let surface else {
                return nil
            }
            var words: [String] = []
            if let task = accessibilityDescription.task {
                words.append(surface.state(ofTaskThatIsDone: task.isChecked))
            }
            if let level = accessibilityDescription.listLevel {
                words.append(String(localized: "Level \(level)", bundle: #bundle))
            }
            if accessibilityDescription.startsQuote {
                words.append(String(localized: "Blockquote", bundle: #bundle))
            }
            return words.isEmpty ? nil : words.joined(separator: ", ")
        }
        set {}
    }

    override var accessibilityLanguage: String? {
        get {
            takeLatestText()
            return accessibility?.language(of: range)
        }
        set {}
    }

    override var accessibilityPath: UIBezierPath? {
        get {
            takeLatestText()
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

    /// The task that the reader checks or unchecks with the element, or `nil` for a part that starts
    /// no task and in a view whose boxes do not react.
    private var reactingTask: TaskBoxSpan? {
        accessibility == nil || surface?.taskResponder == nil ? nil : accessibilityDescription.task
    }

    /// The traits of the part, where a task that reacts is a toggle.
    override var accessibilityTraits: UIAccessibilityTraits {
        get {
            takeLatestText()
            let traits = super.accessibilityTraits
            return reactingTask == nil ? traits : traits.union(.toggleButton)
        }
        set {
            super.accessibilityTraits = newValue
        }
    }

    /// Whether Full Keyboard Access and Switch Control stop at the element to press it.
    override var accessibilityRespondsToUserInteraction: Bool {
        get {
            reactingTask != nil || super.accessibilityRespondsToUserInteraction
        }
        set {
            super.accessibilityRespondsToUserInteraction = newValue
        }
    }

    /// Opens the link that the element stands for, or runs the app's action for its task.
    ///
    /// - Returns: Whether the element did one of them.
    override func accessibilityActivate() -> Bool {
        takeLatestText()
        guard accessibility != nil, let surface else {
            return false
        }
        if let destination {
            surface.onOpenLink?(destination)
            return true
        }
        guard let responder = surface.taskResponder, let task = reactingTask,
            let shown = responder.task(markedAt: task.markerStart, isChecked: task.isChecked)
        else {
            return false
        }
        return responder.perform(shown)
    }
}
