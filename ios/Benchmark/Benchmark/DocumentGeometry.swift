import CoreText
import Foundation
import RorkMarkdown
import UIKit

/// Writes where everything in a document lies, one text file for each document and setting.
///
/// Two folders of these files, written before and after a change to the layout, show what the
/// change moved. Each row names an item by its kind and its place, and then gives its values.
///
/// ```
/// unit 3 above=8 height=40.5 text="A paragraph"
/// line 3/12 end=20 x=0 y=20.25 width=61.5 height=20.25 baseline=35.75
/// ```
///
/// The place is the number of an element, then a UTF-16 offset in the element's text, then a count
/// where one offset holds several items. A rectangle has only a count. Distances are in points from
/// the top left of the element, so an element that changes its height leaves the rows of the
/// elements below it alone. The numbers are rounded to six digits after the point, which keeps
/// multiples of 1/64 point exact and hides what adding floating-point numbers in another order
/// changes.
///
/// `docs/Testing.md` lists the kinds of rows.
@MainActor
enum DocumentGeometry {
    /// How a file lays out its document.
    private struct Setting {
        var width: CGFloat = 370
        var textSize = TextSize.standard
        var style = Style.standard

        /// Whether the document arrives in the appends of ``DocumentAppends`` instead of whole.
        var isStreamed = false

        var name: String {
            var parts = ["\(Int(width))", textSize.rawValue]
            if style == .custom {
                parts.append(style.rawValue)
            }
            if isStreamed {
                parts.append("streamed")
            }
            return parts.joined(separator: "-")
        }
    }

    private enum TextSize: String, CaseIterable {
        case smallest
        case standard
        case largest

        var category: UIContentSizeCategory {
            switch self {
            case .smallest: .extraSmall
            case .standard: .large
            case .largest: .accessibilityExtraExtraExtraLarge
            }
        }
    }

    private enum Style: String {
        /// The look of a document that the app does not style.
        case standard

        /// Uneven paddings, backgrounds, borders, line heights and fonts, all of which an app can
        /// set.
        case custom
    }

    /// The settings of the documents in `fixtures/short-documents`.
    private static let shortDocumentSettings =
        [320, 370, 700].flatMap { width in
            TextSize.allCases.map { Setting(width: width, textSize: $0) }
        } + [Setting(style: .custom), Setting(isStreamed: true)]

    /// The settings of the longer documents in `fixtures/documents`.
    private static let documentSettings = [
        Setting(), Setting(width: 700), Setting(textSize: .largest), Setting(style: .custom),
    ]

    /// The bytes of the longest document whose file has carets, selections and glyphs in each
    /// setting.
    ///
    /// A longer document of `fixtures/short-documents` has them only in the standard setting.
    private static let detailedLength = 2_000

    private static let allHeights = -CGFloat.infinity..<CGFloat.infinity

    /// The pixels per point that the rectangles are placed for.
    private static let scale: CGFloat = 3

    /// Writes the files of every document and setting.
    ///
    /// - Parameter path: The path of a folder, which exists. In the simulator it can be any folder
    ///   of the Mac.
    static func write(to path: String?) async {
        guard let path else {
            print("Name a folder with -output.")
            return
        }
        let folder = URL(filePath: path, directoryHint: .isDirectory)
        let images = ImageRenderer(BenchmarkImageRenderer())
        var count = 0
        for (directory, settings) in [
            ("short-documents", shortDocumentSettings), ("documents", documentSettings),
        ] {
            for name in names(in: directory) {
                let text = resource(name, extension: "md", subdirectory: directory)
                for setting in settings {
                    let isDetailed =
                        directory == "short-documents"
                        && (text.count <= detailedLength || setting.name == Setting().name)
                    let rows = await rows(
                        of: text,
                        in: setting,
                        images: images,
                        isDetailed: isDetailed
                    )
                    let file = folder.appending(path: "\(name)-\(setting.name).txt")
                    do {
                        try Data(rows.utf8).write(to: file)
                    } catch {
                        print("\(file.path()) cannot be written: \(error)")
                        return
                    }
                    count += 1
                }
            }
        }
        print("Wrote \(count) files to \(path).")
    }

    /// Returns the names of the Markdown files in a folder that the app carries, in order.
    private static func names(in directory: String) -> [String] {
        let files =
            Bundle.main.urls(forResourcesWithExtension: "md", subdirectory: directory) ?? []
        return files.map { $0.deletingPathExtension().lastPathComponent }.sorted()
    }

    /// Lays out a document and returns the rows of its file.
    private static func rows(
        of text: [UInt8],
        in setting: Setting,
        images: ImageRenderer,
        isDetailed: Bool
    ) async -> String {
        let traits = UITraitCollection(preferredContentSizeCategory: setting.textSize.category)
        let standard = LayoutStyle.standard(for: traits)
        let storage = DocumentStorage(
            width: setting.width,
            style: setting.style == .custom ? customStyle(from: standard) : standard,
            pause: { duration in
                await pause(for: duration, whileStreaming: setting.isStreamed)
            },
            largeTextLength: .max
        )
        storage.layout.codeHighlighter = CodeHighlighter(BenchmarkHighlighter())
        storage.layout.setImageRenderer(images)
        var rows = Rows()
        if setting.isStreamed {
            var shown: [UInt8] = []
            for bytes in DocumentAppends.split(text) {
                shown += bytes
                storage.update(text: String(decoding: shown, as: UTF8.self), isComplete: false)
                await storage.layout.waitForLayout()
                rows.add(
                    "step",
                    "\(shown.count)",
                    ("height", .number(storage.layout.height)),
                    ("units", .count(storage.layout.allFragments().count))
                )
            }
        }
        storage.update(text: String(decoding: text, as: UTF8.self), isComplete: true)
        await storage.layout.waitForLayout()
        add(storage.layout, to: &rows, isDetailed: isDetailed)
        return rows.text
    }

    /// Waits as a document asks, except where the wait would let the clock decide what a row says.
    ///
    /// While a document streams, text after a single `$` stays hidden for at most 400 ms. How many
    /// appends fall into that time differs between runs, so the text stays hidden until the parser
    /// knows what it is. A document also waits after each call of the highlighter, for as long as
    /// the call took, and that wait ends at once.
    private nonisolated static func pause(
        for duration: Duration,
        whileStreaming isStreaming: Bool
    ) async {
        if isStreaming, duration == .milliseconds(400) {
            try? await Task.sleep(for: .seconds(86_400))
        }
    }

    private static func add(_ document: DocumentLayout, to rows: inout Rows, isDetailed: Bool) {
        let fragments = document.allFragments()
        let whole = CGRect(x: 0, y: 0, width: document.width, height: document.height)
        let cards = document.cards(in: whole)
        let kinds = Dictionary(cards.map { ($0.id, $0.kind) }, uniquingKeysWith: { $1 })
        rows.add(
            "reply",
            "0",
            ("width", .number(document.width)),
            ("height", .number(document.height)),
            ("units", .count(fragments.count))
        )
        for card in cards {
            let (element, frame) = place(card.frame, among: fragments)
            rows.add(
                "card",
                "\(element)",
                [
                    ("kind", .name("\(card.kind)")),
                    ("from", .number(card.content.lowerBound)),
                    ("to", .number(card.content.upperBound)),
                    ("language", .text(card.languageName ?? "")),
                ] + Rows.fields(of: card.background) + Rows.fields(of: frame)
            )
        }
        let backgrounds = document.backgrounds(in: whole).sorted {
            ($0.frame.minY, $0.frame.minX) < ($1.frame.minY, $1.frame.minX)
        }
        for background in backgrounds {
            let (element, frame) = place(background.frame, among: fragments)
            rows.add(
                "background",
                "\(element)",
                Rows.fields(of: background.background) + Rows.fields(of: frame)
            )
        }
        var bottom: CGFloat = 0
        for (index, fragment) in fragments.enumerated() {
            let layout = fragment.layout
            rows.add(
                "unit",
                "\(index)",
                ("above", .number(fragment.top - bottom)),
                ("height", .number(layout.height)),
                ("advance", .number(layout.advance)),
                ("leading", .number(layout.leadingSpacing)),
                ("width", .number(layout.contentWidth)),
                ("card", .name(fragment.card.flatMap { kinds[$0] }.map { "\($0)" } ?? "none")),
                ("text", .text(layout.text))
            )
            bottom = fragment.top + layout.height
            add(layout, ofElement: index, to: &rows)
            if isDetailed {
                addDetails(of: fragment, in: document, ofElement: index, to: &rows)
            }
        }
    }

    /// Returns the fragment that a box behind the fragments starts at, and the box in points from
    /// the top left of that fragment.
    private static func place(_ frame: CGRect, among fragments: [PlacedFragment]) -> (Int, CGRect) {
        let index =
            fragments.firstIndex { $0.top + $0.layout.height > frame.minY }
            ?? max(0, fragments.count - 1)
        let top = fragments.indices.contains(index) ? fragments[index].top : 0
        return (index, frame.offsetBy(dx: 0, dy: -top))
    }

    private static func add(
        _ layout: any LayoutFragment,
        ofElement element: Int,
        to rows: inout Rows
    ) {
        let across = layout.horizontalInkExtent ?? 0...0
        let down = layout.verticalInkExtent ?? 0...0
        rows.add(
            "ink",
            "\(element)",
            ("left", .number(across.lowerBound)),
            ("right", .number(across.upperBound)),
            ("top", .number(down.lowerBound)),
            ("bottom", .number(down.upperBound))
        )
        rows.add("drawing", "\(element)", Rows.fields(of: layout.drawingBounds))
        for (line, range) in lineRanges(of: layout).enumerated() {
            rows.add(
                "line",
                "\(element)/\(range.lowerBound)",
                [("end", .count(range.upperBound))]
                    + Rows.fields(of: layout.lines[line].bounds)
                    + [("baseline", .number(layout.lines[line].baseline))]
            )
        }
        let rectangles = layout.rectangles(lines: layout.lines.indices, scale: scale)
        for (index, rectangle) in rectangles.enumerated() {
            rows.add("rectangle", "\(element)/\(index)", Rows.fields(of: rectangle))
        }
        for link in layout.links {
            for (index, frame) in link.frames.enumerated() {
                rows.add(
                    "link",
                    "\(element)/\(link.range.lowerBound)/\(index)",
                    [("end", .count(link.range.upperBound)), ("to", .text(link.destination))]
                        + Rows.fields(of: frame)
                )
            }
        }
        for formula in layout.formulas {
            rows.add(
                "formula",
                "\(element)/\(formula.range.lowerBound)",
                ("end", .count(formula.range.upperBound)),
                ("display", .name("\(formula.isDisplay)")),
                ("closed", .name("\(formula.isClosed)")),
                ("source", .name("\(formula.showsSource)"))
            )
        }
        for card in layout.formulaCards {
            let place = "\(element)/\(layout.start(ofLine: card.line))"
            rows.add(
                "formula-card",
                place,
                [
                    ("from", .number(card.content.lowerBound)),
                    ("to", .number(card.content.upperBound)),
                ] + Rows.fields(of: card.frame)
            )
            let rectangles = (layout as? CoreBlockLayout)?
                .rectangles(on: card, drawingIn: allHeights, scale: scale)
            for (index, rectangle) in (rectangles ?? []).enumerated() {
                rows.add("card-rectangle", "\(place)/\(index)", Rows.fields(of: rectangle))
            }
        }
        for image in layout.images {
            rows.add(
                "image",
                "\(element)/\(image.offset)",
                [("source", .text(image.image.source))] + Rows.fields(of: image.frame)
            )
        }
    }

    private static func addDetails(
        of fragment: PlacedFragment,
        in document: DocumentLayout,
        ofElement element: Int,
        to rows: inout Rows
    ) {
        let layout = fragment.layout
        let texts = SelectedTexts()
        let extent = fragment.verticalExtent
        let area = CGRect(
            x: 0,
            y: extent.lowerBound,
            width: document.width,
            height: extent.upperBound - extent.lowerBound
        )
        for (line, range) in lineRanges(of: layout).enumerated() {
            let selection = document.selectionRects(
                from: DocumentTextPosition(fragment: fragment.id, offset: range.lowerBound),
                to: DocumentTextPosition(fragment: fragment.id, offset: range.upperBound),
                in: area,
                keeping: texts
            )
            for (index, part) in selection.enumerated() {
                let placed = part.unscrolledRect.offsetBy(dx: 0, dy: -fragment.top)
                rows.add(
                    "selection",
                    "\(element)/\(range.lowerBound)/\(index)",
                    [("right-to-left", .name("\(part.isRightToLeft)"))] + Rows.fields(of: placed)
                )
            }
            for (index, glyph) in glyphs(of: layout, onLine: line).enumerated() {
                rows.add(
                    "glyph",
                    "\(element)/\(range.lowerBound)/\(index)",
                    [("id", .count(Int(glyph.id)))] + glyph.font + [
                        ("color", .color(glyph.color)),
                        ("x", .number(glyph.position.x)),
                        ("y", .number(glyph.position.y)),
                        ("line-x", .number(glyph.lineOrigin.x)),
                        ("line-y", .number(glyph.lineOrigin.y)),
                    ]
                )
            }
        }
        func addCaret(at offset: Int) {
            let position = DocumentTextPosition(fragment: fragment.id, offset: offset)
            let caret = document.caretRect(at: position, keeping: texts) ?? .null
            let placed = caret.offsetBy(dx: 0, dy: -fragment.top)
            rows.add("caret", "\(element)/\(offset)", Rows.fields(of: placed))
        }
        var offset = 0
        while offset < layout.textLength {
            addCaret(at: offset)
            offset = max(offset + 1, layout.characterRange(containing: offset).upperBound)
        }
        addCaret(at: offset)
    }

    /// Returns the UTF-16 offsets of the text that each line holds.
    private static func lineRanges(of layout: any LayoutFragment) -> [Range<Int>] {
        let starts = layout.lines.indices.map { layout.start(ofLine: $0) }
        return zip(starts, starts.dropFirst() + [layout.textLength]).map { $0..<max($0, $1) }
    }

    private struct Glyph {
        var id: CGGlyph

        /// The fields of the font that the glyph draws in.
        var font: [(String, Rows.Value)]

        var color: UIColor
        var position: CGPoint

        /// The point that an emoji's image keeps its fraction of a pixel from.
        var lineOrigin: CGPoint
    }

    /// Returns the glyphs of a line from the left, whatever runs the layout draws them in.
    ///
    /// They count the glyphs of a formula that scrolls on a card of its own.
    private static func glyphs(of layout: any LayoutFragment, onLine line: Int) -> [Glyph] {
        var runs = layout.glyphRuns(lines: line..<line + 1)
        if let card = layout.formulaCards.first(where: { $0.line == line }),
            let layout = layout as? CoreBlockLayout
        {
            runs += layout.glyphRuns(on: card, drawingIn: allHeights)
        }
        return runs.flatMap { run in
            let font = Rows.fields(of: run.font)
            return zip(run.glyphs, run.positions).map { glyph, position in
                Glyph(
                    id: glyph,
                    font: font,
                    color: run.color,
                    position: CGPoint(x: Rows.rounded(position.x), y: Rows.rounded(position.y)),
                    lineOrigin: run.lineOrigin
                )
            }
        }
        .sorted {
            ($0.position.x, $0.position.y, $0.id) < ($1.position.x, $1.position.y, $1.id)
        }
    }

    /// The rows of one file.
    private struct Rows {
        enum Value {
            case number(CGFloat)
            case count(Int)
            case color(UIColor)

            /// A word without spaces and quotation marks.
            case name(String)

            /// Any text, which the file quotes as JSON does.
            case text(String)
        }

        private static let lightMode = UITraitCollection(userInterfaceStyle: .light)

        private(set) var text = ""

        mutating func add(_ kind: String, _ place: String, _ fields: (String, Value)...) {
            add(kind, place, fields)
        }

        mutating func add(_ kind: String, _ place: String, _ fields: [(String, Value)]) {
            text += "\(kind) \(place)"
            for (name, value) in fields {
                text += " \(name)=\(Self.written(value))"
            }
            text += "\n"
        }

        static func fields(of frame: CGRect) -> [(String, Value)] {
            [
                ("x", .number(frame.origin.x)), ("y", .number(frame.origin.y)),
                ("width", .number(frame.width)), ("height", .number(frame.height)),
            ]
        }

        /// Returns the name and the size of a font, with its slant and the values of its variation
        /// axes if it has them.
        ///
        /// Fonts that draw differently can share a name, such as the system font in two optical
        /// sizes. The axes come from Core Graphics, because `CTFontCopyVariation` reports none for
        /// some hidden fonts, such as `.ThonburiUI-Bold` (iOS 27.2 simulator, 2026-12-22).
        static func fields(of font: UIFont) -> [(String, Value)] {
            var fields: [(String, Value)] = [
                ("font", .text(font.fontName)), ("size", .number(font.pointSize)),
            ]
            let slant = CTFontGetMatrix(font).c
            if slant != 0 {
                fields.append(("slant", .number(slant)))
            }
            let axes = CTFontCopyGraphicsFont(font, nil).variations as? [String: CGFloat] ?? [:]
            if !axes.isEmpty {
                let values = axes.sorted { $0.key < $1.key }
                    .map { "\($0.key) \(written($0.value))" }
                fields.append(("axes", .text(values.joined(separator: ", "))))
            }
            return fields
        }

        /// Returns the look of a box, or no fields for a box that draws nothing.
        static func fields(of background: BlockBackground?) -> [(String, Value)] {
            background.map { background in
                [
                    ("color", .color(background.color)),
                    ("radius", .number(background.cornerRadius)),
                    ("border", .number(background.borderWidth)),
                    ("border-color", .color(background.borderColor)),
                ]
            } ?? []
        }

        static func fields(of rectangle: TextRectangle) -> [(String, Value)] {
            let kind: [(String, Value)] =
                switch rectangle.kind {
                case let .checkedTaskBox(cornerRadius):
                    [("kind", .name("checkedTaskBox")), ("radius", .number(cornerRadius))]
                case let .uncheckedTaskBox(cornerRadius):
                    [("kind", .name("uncheckedTaskBox")), ("radius", .number(cornerRadius))]
                default:
                    [("kind", .text("\(rectangle.kind)"))]
                }
            return kind + [("color", .color(rectangle.color))] + fields(of: rectangle.frame)
        }

        private static func written(_ value: Value) -> String {
            switch value {
            case let .number(number): written(number)
            case let .count(count): "\(count)"
            case let .color(color): written(color)
            case let .name(name): name
            case let .text(text): written(text)
            }
        }

        /// Returns a number as exact as the file holds it.
        static func rounded(_ number: CGFloat) -> CGFloat {
            (number * 1_000_000).rounded() / 1_000_000
        }

        private static func written(_ number: CGFloat) -> String {
            let value = Double(rounded(number))
            if value == value.rounded(), abs(value) < 1e15 {
                return "\(Int(value))"
            }
            return "\(value)"
        }

        /// Returns a color as its eight digits in sRGB in light mode, with the alpha last.
        private static func written(_ color: UIColor) -> String {
            var (red, green, blue, alpha): (CGFloat, CGFloat, CGFloat, CGFloat) = (0, 0, 0, 0)
            color.resolvedColor(with: lightMode)
                .getRed(&red, green: &green, blue: &blue, alpha: &alpha)
            return "#"
                + [red, green, blue, alpha].map { component in
                    let byte = UInt8(min(max(component, 0), 1) * 255 + 0.5)
                    return (byte < 16 ? "0" : "") + String(byte, radix: 16)
                }.joined()
        }

        private static func written(_ text: String) -> String {
            let encoder = JSONEncoder()
            encoder.outputFormatting = .withoutEscapingSlashes
            guard let data = try? encoder.encode(text) else {
                preconditionFailure("A text of the document cannot be encoded.")
            }
            return String(decoding: data, as: UTF8.self)
        }
    }

    /// Returns a look that differs from the standard one in every part that moves text or boxes.
    private static func customStyle(from standard: LayoutStyle) -> LayoutStyle {
        let box = BlockBackground(
            color: .systemYellow,
            cornerRadius: 9,
            borderColor: .systemOrange,
            borderWidth: 2
        )
        let serif = UIFont(name: "Georgia", size: standard.body.font.pointSize)
        let slant = CGAffineTransform(a: 1, b: 0, c: 0.25, d: 1, tx: 0, ty: 0)
        var style = standard
        style.body.lineHeight = .multiple(factor: 1.6)
        style.headings[0].lineHeight = .leading(increase: 14)
        style.headingPadding[0] = BlockPadding(top: 6, left: 21, bottom: 3, right: 8)
        style.headingBackgrounds[0] = box
        style.headingSpacing[0] = 19
        style.codeSpan.font = serif
        style.link.isUnderlined = true
        style.code.lineHeight = .natural
        style.codeHeader = nil
        style.codeBlockPadding = BlockPadding(top: 5, left: 23, bottom: 9, right: 3)
        style.codeBlockSpacing = 2
        style.mathBlockPadding = BlockPadding(top: 11, left: 7, bottom: 2, right: 13)
        style.mathBlockBackground = box
        style.thematicBreakHeight = 3
        style.thematicBreakPadding = BlockPadding(top: 4, left: 30, bottom: 12, right: 10)
        style.table.font = serif
        style.table.lineHeight = .multiple(factor: 1.4)
        style.table.cellPadding = BlockPadding(top: 3, left: 17, bottom: 6, right: 5)
        style.table.card = box
        style.quoteFont = serif.map {
            UIFont(descriptor: $0.fontDescriptor.withMatrix(slant), size: $0.pointSize)
        }
        style.quoteLineHeight = .leading(increase: 9)
        style.quoteParagraphSpacing = 3
        style.quoteRuleWidth = 6
        style.lists.updateEach { level in
            level.indent = 42
            level.markerSpacing = 3
            level.bulletSize = 9
            level.paragraphSpacing = 2
        }
        return style
    }
}
