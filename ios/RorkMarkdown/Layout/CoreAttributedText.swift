import CRorkMarkdown
import SwiftUI
import UIKit

/// The text of an element that the core builds with the attributes of a style.
///
/// It is `Sendable`, with its pointers `nonisolated(unsafe)`, because the core never changes the
/// text once it creates it, and every call on it except the free call may run on any thread at the
/// same time as others. ``Values`` hold the text while they read from it, so `deinit`, which frees
/// it, runs only after the last read has ended.
final class CoreAttributedText: Sendable {
    /// Some of the values that the text holds, read in place.
    typealias Values<Element> = CoreValues<CoreAttributedText, Element>

    /// What the core gives for the text. ``runs`` and the like read its arrays.
    nonisolated(unsafe) let contents: RmdAttributedTextContents

    /// The colors by the numbers that ``runs`` have for them.
    let colors: [UIColor]

    /// The images that have boxes, in the order of the text.
    let attachments: [AttachmentSpan]

    private nonisolated(unsafe) let pointer: OpaquePointer

    /// Takes ownership of a text from `rmd_attributed_text_create`.
    ///
    /// - Throws: ``CoreFontState/Failure/status(_:)`` if the core does not give what it holds.
    ///
    /// - Parameters:
    ///   - text: The text.
    ///   - colors: The colors by the numbers that the text has for them.
    ///   - images: The images that have boxes, in the order of the text.
    ///   - renderer: The renderer that gave the boxes their sizes.
    init(
        taking text: OpaquePointer,
        colors: [UIColor],
        images: [MarkdownImage],
        renderer: ImageRenderer?
    ) throws(CoreFontState.Failure) {
        var contents = RmdAttributedTextContents()
        let status = rmd_attributed_text_contents(text, &contents)
        self.contents = contents
        self.colors = colors
        attachments =
            renderer.map { renderer in
                let boxes = UnsafeBufferPointer(
                    start: contents.input.attachments,
                    count: contents.input.attachment_count
                )
                return zip(boxes, images).map { box, image in
                    AttachmentSpan(
                        location: Int(box.offset),
                        identity: box.identity,
                        image: image,
                        renderer: renderer
                    )
                }
            } ?? []
        pointer = text
        guard status == RMD_OK else {
            throw .status(status)
        }
    }

    deinit {
        var pointer: OpaquePointer? = pointer
        _ = rmd_attributed_text_free(&pointer)
    }

    /// The text.
    var string: String {
        withExtendedLifetime(self) {
            let characters = UnsafeBufferPointer(
                start: contents.input.text,
                count: contents.input.text_length
            )
            return String(decoding: characters, as: UTF16.self)
        }
    }

    /// The runs in the order of the text.
    var runs: Values<RmdTextRun> {
        Values(owner: self, base: contents.input.runs, count: contents.input.run_count)
    }

    /// The styles of the paragraphs in the order of the text.
    var styledParagraphs: Values<RmdStyledParagraphs> {
        Values(
            owner: self,
            base: contents.input.styled_paragraphs,
            count: contents.input.styled_paragraph_count
        )
    }

    /// The cells of a table row in the order of the text, or nothing for any other text.
    var cells: Values<RmdCellText> {
        Values(owner: self, base: contents.input.cells, count: contents.input.cell_count)
    }

    /// The UTF-16 offsets of each cell of a table row in the order of the text.
    var cellRanges: [Range<Int>] {
        cells.map { Int($0.start)..<Int($0.end) }
    }

    /// A link and the range of its text.
    struct Link {
        var range: Range<Int>
        var destination: String
    }

    /// The links in the order of the text, whose addresses are strings of an element.
    func links(in element: TextElement) -> [Link] {
        Values(owner: self, base: contents.links, count: contents.link_count).map { link in
            Link(
                range: Int(link.start)..<Int(link.end),
                destination: element.string(at: link.destination)
            )
        }
    }

    /// The formulas in the order of the text, each with the offset of its opening delimiter in the
    /// source text.
    var formulas: [(identity: UInt32, formula: FormulaAttachment)] {
        let delimiters = Values(
            owner: self,
            base: contents.delimiters,
            count: contents.delimiter_count
        )
        let formulas = Values(
            owner: self,
            base: contents.input.formulas,
            count: contents.input.formula_count
        )
        return zip(formulas, delimiters).map { formula, delimiters in
            let attachment = FormulaAttachment(
                range: Int(formula.start)..<Int(formula.end),
                opening: Self.string(delimiters.opening, delimiters.opening_length),
                closing: Self.string(delimiters.closing, delimiters.closing_length),
                isDisplay: formula.is_display,
                isIsolated: delimiters.is_isolated,
                isClosed: formula.is_closed,
                showsSource: formula.shows_source
            )
            return (formula.identity, attachment)
        }
    }

    /// The headings in the order of the text.
    var headings: [HeadingSpan] {
        Values(owner: self, base: contents.headings, count: contents.heading_count).map {
            HeadingSpan(range: Int($0.start)..<Int($0.end), level: Int($0.level))
        }
    }

    private static func string(_ characters: UnsafePointer<UInt16>?, _ count: Int) -> String {
        String(decoding: UnsafeBufferPointer(start: characters, count: count), as: UTF16.self)
    }

    /// The bullets and the boxes of tasks in the order of the text.
    var listMarkers: Values<RmdListMarker> {
        Values(owner: self, base: contents.list_markers, count: contents.list_marker_count)
    }

    /// The boxes among ``listMarkers``, in the order of the text.
    var taskBoxes: [TaskBoxSpan] {
        listMarkers.compactMap { marker in
            marker.isTask
                ? TaskBoxSpan(
                    location: Int(marker.start),
                    isChecked: marker.kind == RMD_LIST_MARKER_COMPLETED_TASK,
                    markerStart: Int(marker.source_start)
                ) : nil
        }
    }

    /// The quotes whose rules the layout draws, where a quote comes after those inside it.
    var quotes: Values<RmdQuote> {
        Values(owner: self, base: contents.quotes, count: contents.quote_count)
    }

    /// The text of each quote, also of those beside a card, whose rules the element does not draw.
    var quotedText: [QuotedText] {
        Values(owner: self, base: contents.quoted_text, count: contents.quoted_text_count).map {
            QuotedText(range: Int($0.start)..<Int($0.end), isStart: $0.is_start)
        }
    }

    /// The places where the text of another list item starts, in the order of the text.
    var listItemStarts: [ListItemStart] {
        Values(
            owner: self,
            base: contents.list_item_starts,
            count: contents.list_item_start_count
        ).map { start in
            ListItemStart(
                location: Int(start.offset),
                level: start.level == 0 ? nil : Int(start.level)
            )
        }
    }

    /// The UTF-16 offsets of what each record of the element shows, for text built with them.
    ///
    /// The range of a list starts with its first marker, and that of a block inside an item starts
    /// after the item's marker. A range can start or end inside a grapheme cluster. It is empty for
    /// a record that shows nothing.
    ///
    /// The text holds the places of the whole element, unless it is the text of one cell.
    var recordRanges: [Range<Int>] {
        Values(
            owner: self,
            base: contents.record_ranges,
            count: contents.record_range_count
        ).map { Int($0.start)..<Int($0.end) }
    }

    /// The UTF-16 offsets of the paragraphs that hold only a thematic break.
    var thematicBreakParagraphs: Set<Int> {
        let characters = Values(
            owner: self,
            base: contents.input.text,
            count: contents.input.text_length
        )
        return Set(
            thematicBreaks.lazy.map { Int($0.offset) }.filter { characters[$0] == 0x200B }
        )
    }

    /// The thematic breaks in the order of the text.
    var thematicBreaks: Values<RmdThematicBreak> {
        Values(
            owner: self,
            base: contents.thematic_breaks,
            count: contents.thematic_break_count
        )
    }

    /// A shape that the layout draws over a character of the text.
    enum Shape {
        case listMarker(RmdListMarker)

        /// A rule whose top lies `ascent` points above the baseline, before it moves to a whole
        /// point.
        case thematicBreak(RmdThematicBreak, ascent: CGFloat)
    }

    /// The shapes in the order of the text, where a marker comes before a thematic break on the
    /// same character.
    var shapes: [Shape] {
        var markers = Array(listMarkers)[...]
        var thematicBreaks = Array(thematicBreaks)[...]
        return Values(
            owner: self,
            base: contents.input.shapes,
            count: contents.input.shape_count
        ).compactMap { shape in
            if markers.first?.start == shape.start {
                return markers.popFirst().map(Shape.listMarker)
            }
            return thematicBreaks.popFirst().map { .thematicBreak($0, ascent: shape.ascent) }
        }
    }
}

/// What the core asks while it builds a text, behind the context of `rmd_attributed_text_create`.
private struct TextRequests {
    let state: CoreFontState
    let style: CoreLayoutStyle
    let records: ElementRecords
    let imageRenderer: ImageRenderer?

    /// The images of the paragraph or the heading that the core last asked about, with the
    /// positions of its records.
    private var paragraph: (records: Range<Int>, images: ParagraphImages)?

    /// The images that got a size, in the order of the text.
    private(set) var images: [MarkdownImage] = []

    init(
        state: CoreFontState,
        style: CoreLayoutStyle,
        records: ElementRecords,
        imageRenderer: ImageRenderer?
    ) {
        self.state = state
        self.style = style
        self.records = records
        self.imageRenderer = imageRenderer
    }

    /// Finds a face of a font of the style in the font state.
    static let font: RmdStyleFontCallback = { context, font, traits, out in
        guard let requests = context?.assumingMemoryBound(to: Self.self), let out else {
            return false
        }
        let style = requests.pointee.style
        let faces = style.style.faces
        var face = faces.face(
            of: style.fonts[Int(font)],
            isBold: traits & RMD_FONT_TRAIT_BOLD != 0,
            isItalic: traits & RMD_FONT_TRAIT_ITALIC != 0
        )
        if traits & RMD_FONT_TRAIT_MONOSPACED_DIGITS != 0 {
            face = faces.withMonospacedDigits(face)
        }
        guard let index = try? requests.pointee.state.instance(of: face) else {
            return false
        }
        out.pointee = index
        return true
    }

    /// Finds the fonts of formulas beside text in a font of the style.
    static let formulaFonts: RmdFormulaFontsCallback = { context, font, out in
        guard let requests = context?.assumingMemoryBound(to: Self.self), let out else {
            return false
        }
        let state = requests.pointee.state
        let style = requests.pointee.style
        guard
            let faces = style.style.formulaFonts.faces(
                beside: style.fonts[Int(font)],
                of: style.style.faces
            ),
            let fonts = try? RmdFormulaFonts(faces, in: state)
        else {
            return false
        }
        out.pointee = fonts
        return true
    }

    /// Finds where a font of the style draws its bullet.
    static let bulletBounds: RmdBulletBoundsCallback = { context, font, out in
        guard let requests = context?.assumingMemoryBound(to: Self.self), let out else {
            return
        }
        let disc = Bullet.discBounds(in: requests.pointee.style.fonts[Int(font)])
        out.pointee = RmdGlyphBounds(
            x: disc.minX,
            y: disc.minY,
            width: disc.width,
            height: disc.height
        )
    }

    /// Asks the renderer for the size of an image.
    static let imageSize: RmdImageSizeCallback = {
        context,
        record,
        maximumWidth,
        lineHeight,
        width,
        height in
        guard let requests = context?.assumingMemoryBound(to: Self.self), let width, let height
        else {
            return false
        }
        let size = requests.pointee.size(
            ofImageAt: Int(record),
            maximumWidth: maximumWidth,
            lineHeight: lineHeight
        )
        guard let size else {
            return false
        }
        width.pointee = size.width
        height.pointee = size.height
        return true
    }

    private mutating func size(
        ofImageAt record: Int,
        maximumWidth: CGFloat,
        lineHeight: CGFloat
    ) -> CGSize? {
        let context = MarkdownImageContext(
            maximumWidth: maximumWidth,
            lineHeight: lineHeight,
            dynamicTypeSize: style.style.dynamicTypeSize
        )
        guard
            let image = paragraphImages(around: record)[record],
            let size = imageRenderer?.size(of: image, in: context)
        else {
            return nil
        }
        images.append(image)
        return size
    }

    /// Returns the images of the paragraph, the heading or the table cell that holds a record.
    ///
    /// The core asks for the images in the order of the text, so each paragraph is read once.
    private mutating func paragraphImages(around record: Int) -> ParagraphImages {
        if let paragraph, paragraph.records.contains(record) {
            return paragraph.images
        }
        let start =
            records[..<record].lastIndex { $0.kind == .paragraph || $0.kind == .heading } ?? 0
        let images = ParagraphImages(under: start, in: records)
        paragraph = (start..<start + Int(records[start].size), images)
        return images
    }
}

extension RmdFormulaFonts {
    fileprivate init(
        _ faces: FormulaFonts.Faces,
        in state: CoreFontState
    ) throws(CoreFontState.Failure) {
        self.init(
            math: try state.instance(of: faces.math),
            text: RmdTextFonts(
                regular: try state.instance(of: faces.regular),
                bold: try state.instance(of: faces.bold),
                italic: try state.instance(of: faces.italic),
                bold_italic: try state.instance(of: faces.boldItalic),
                sans_serif: try state.instance(of: faces.sansSerif),
                monospace: try state.instance(of: faces.monospaced)
            )
        )
    }
}

extension CoreFontState {
    /// Builds the text of an element or of one table cell with the attributes of a style.
    ///
    /// The text of a table row holds the texts of its cells with a tab between two of them.
    ///
    /// - Parameters:
    ///   - records: The records of the element or of the cell.
    ///   - style: The style.
    ///   - width: The width in points of the block.
    ///   - wrappingWidth: The width in points that lines break to fit, or infinity for none.
    ///   - inset: The space in points between the left edge of the document and the block's
    ///     padding.
    ///   - codeColors: The colors of the lines of a code block.
    ///   - firstCodeLine: The index in the whole code block of the element's first line.
    ///   - sourceFormulas: The formulas that show their source without the core reading them, by
    ///     the offsets of their opening delimiters in the source text.
    ///   - imageRenderer: The renderer that gives the box of each image its size, or `nil` to show
    ///     the alternative text of every image.
    ///   - simplification: What the text gives up of its look so that the core takes it.
    ///   - locatesRecords: Whether the text tells what each record shows, which only copying and the
    ///     fade of new text need.
    /// - Returns: The text.
    /// - Throws: ``Failure/status(_:)`` if the core refuses a font.
    func attributedText(
        of records: ElementRecords,
        style: CoreLayoutStyle,
        width: CGFloat,
        wrappingWidth: CGFloat,
        inset: CGFloat = 0,
        codeColors: CodeColors = CodeColors(),
        firstCodeLine: Int = 0,
        sourceFormulas: Set<UInt32> = [],
        imageRenderer: ImageRenderer? = nil,
        simplification: CoreBlockLayout.Simplification = .none,
        locatesRecords: Bool = false
    ) throws(Failure) -> CoreAttributedText {
        var colors = style.colors
        let runs = Self.runs(of: codeColors, from: firstCodeLine, adding: &colors)
        let isSimplified = simplification != .none
        let renderer = isSimplified ? nil : imageRenderer
        let shownAsSource =
            sourceFormulas.isEmpty
            ? [] : records.lazy.map(\.start).filter(sourceFormulas.contains)
        var requests = TextRequests(
            state: self,
            style: style,
            records: records,
            imageRenderer: renderer
        )
        var text: OpaquePointer?
        let status = withUnsafeMutablePointer(to: &requests) { requests in
            runs.withUnsafeBufferPointer { runs in
                shownAsSource.withUnsafeBufferPointer { shownAsSource in
                    var options = RmdAttributedTextOptions(
                        width: width,
                        wrapping_width: wrappingWidth,
                        inset: inset,
                        code_colors: runs.baseAddress,
                        code_color_count: runs.count,
                        source_formulas: shownAsSource.baseAddress,
                        source_formula_count: shownAsSource.count,
                        context: UnsafeMutableRawPointer(requests),
                        font: TextRequests.font,
                        formula_fonts: isSimplified ? nil : TextRequests.formulaFonts,
                        image_size: renderer == nil ? nil : TextRequests.imageSize,
                        bullet_bounds: TextRequests.bulletBounds,
                        cell: records.cell.map(UInt32.init) ?? RMD_NO_INDEX,
                        is_plain_text: simplification == .plainText,
                        locates_records: locatesRecords
                    )
                    return records.element.withPointer { element in
                        rmd_attributed_text_create(state, style.pointer, element, &options, &text)
                    }
                }
            }
        }
        guard status == RMD_OK, let text else {
            throw .status(status)
        }
        return try CoreAttributedText(
            taking: text,
            colors: colors,
            images: requests.images,
            renderer: renderer
        )
    }

    /// Returns how far the text of each list, item and quote around a card starts from the edge of
    /// the document where its lines start.
    ///
    /// - Parameters:
    ///   - element: An element of the card.
    ///   - style: The style.
    ///   - width: The width of the document in points.
    /// - Returns: The distances in points, in the order of the element's
    ///   ``TextElement/cardContainers``.
    /// - Throws: ``Failure/status(_:)`` if the core refuses a font.
    func cardInsets(
        in element: TextElement,
        style: CoreLayoutStyle,
        width: CGFloat
    ) throws(Failure) -> [CGFloat] {
        var requests = TextRequests(
            state: self,
            style: style,
            records: element.records,
            imageRenderer: nil
        )
        var status = RMD_OK
        let capacity = element.cardContainers.count
        let insets = [Double](unsafeUninitializedCapacity: capacity) { insets, count in
            withUnsafeMutablePointer(to: &requests) { requests in
                var options = RmdAttributedTextOptions()
                options.width = width
                options.context = UnsafeMutableRawPointer(requests)
                options.font = TextRequests.font
                options.bullet_bounds = TextRequests.bulletBounds
                status = element.withPointer { element in
                    rmd_text_element_card_insets(
                        element,
                        state,
                        style.pointer,
                        &options,
                        insets.baseAddress,
                        capacity,
                        &count
                    )
                }
            }
        }
        guard status == RMD_OK else {
            throw .status(status)
        }
        return insets.map { CGFloat($0) }
    }

    /// Returns the colors of the lines of an element for the core, and adds the colors that the
    /// style lacks to `colors`.
    private static func runs(
        of codeColors: CodeColors,
        from firstLine: Int,
        adding colors: inout [UIColor]
    ) -> [RmdCodeColor] {
        let lines = codeColors.lines.dropFirst(firstLine).prefix(TextElements.linesPerElement)
        guard lines.contains(where: { !$0.isEmpty }) else {
            return []
        }
        var numbers = NumberedValues(colors)
        var known: [Color: UInt32] = [:]
        var runs: [RmdCodeColor] = []
        for (line, parts) in lines.enumerated() {
            for part in parts {
                let number = known[part.color] ?? numbers.number(of: UIColor(part.color))
                known[part.color] = number
                runs.append(
                    RmdCodeColor(
                        line: UInt32(line),
                        start: UInt32(part.range.lowerBound),
                        end: UInt32(part.range.upperBound),
                        color: number
                    )
                )
            }
        }
        colors = numbers.values
        return runs
    }
}
