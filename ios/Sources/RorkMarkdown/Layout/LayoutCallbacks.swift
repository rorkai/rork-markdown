import CRorkMarkdown
import SwiftUI
import UIKit

/// The answers to what the core asks while it lays out a document.
///
/// The core asks for the fonts and the style of each text, lays the text out and hands over the
/// lines, which become a ``LaidOutElement``. A document has one of these for the calls of the main
/// actor, and each layout job has one of its own. The core asks on the thread that calls it.
final class LayoutCallbacks: TextRequests {
    typealias Simplification = CoreBlockLayout.Simplification

    /// The renderer that gives the boxes of images their sizes, or `nil` to show the alternative
    /// text of every image.
    var documentImageRenderer: ImageRenderer?

    /// The sizes of the pictures that the document knows, or `nil` while it knows none.
    var documentImageSizes: CoreImageSizes?

    /// The colors of the code blocks that have any.
    var codeColors: [DocumentLayout.BlockVersion: CodeColors] = [:]

    /// Whether the core goes on with the next element.
    var shouldContinue: () -> Bool = { true }

    /// Returns when a view of the app shows the code blocks in a language.
    var codeView: (String?) -> RmdCodeViewKind = { _ in RMD_CODE_VIEW_NONE }

    /// Returns the font state for a text that gives up part of its style, or `nil` to leave out
    /// that way of simplifying a text.
    private let fonts: (Simplification) -> CoreFontState?

    /// What the texts of one block share.
    private struct Block {
        let version: DocumentLayout.BlockVersion

        /// The style of the block, which ``CoreDocumentStyle/quotedTable`` is for a table in a
        /// quote.
        let style: CoreLayoutStyle

        /// The font state of every text that keeps its style, because a table row keeps the lines
        /// that it was measured on.
        let fonts: CoreFontState?

        /// The columns of a table, once a row lies in them.
        var columns: TableColumns?
    }

    /// The block that the core last asked about in this call or this job.
    private var block: Block?

    /// The images of the paragraph whose height the core estimates, with the positions of its
    /// records.
    private var estimatedParagraph:
        (element: TextElement, records: Range<Int>, images: ParagraphImages)?

    /// The number of bytes that every element so far has kept, as ``LaidOutElement`` counts them.
    private(set) var byteCount = 0

    /// The colors by the numbers that the latest text has for them.
    private var colors: [UIColor] = []

    /// The colors of the lines of the latest text, which the core reads until it asks for others.
    private var codeColorRuns = UnsafeMutableBufferPointer<RmdCodeColor>(start: nil, count: 0)

    /// Creates the answers for one document or one job.
    init(fonts: @escaping (Simplification) -> CoreFontState? = CoreFontState.forLayout) {
        self.fonts = fonts
    }

    deinit {
        codeColorRuns.deallocate()
    }

    /// Returns answers for a job, with the colors, the renderer of images and the sizes of pictures
    /// that these have now.
    func makeCopy() -> LayoutCallbacks {
        let copy = LayoutCallbacks(fonts: fonts)
        copy.documentImageRenderer = documentImageRenderer
        copy.documentImageSizes = documentImageSizes
        copy.codeColors = codeColors
        return copy
    }

    /// Lets go of what the texts of a call shared once the core has no more questions.
    ///
    /// The next call can lay out the same block in other columns, and the document can get other
    /// text, fonts and renderers before it.
    func endCall() {
        block = nil
        estimatedParagraph = nil
        if state != nil {
            finish()
            colors = []
            setCodeColorRuns([])
        }
    }

    private func setCodeColorRuns(_ runs: [RmdCodeColor]) {
        codeColorRuns.deallocate()
        codeColorRuns = .allocate(capacity: runs.count)
        _ = codeColorRuns.initialize(from: runs)
    }

    /// The functions that the core calls to lay out elements, which keep no reference to this
    /// object.
    var functions: RmdLayoutCallbacks {
        RmdLayoutCallbacks(
            context: Unmanaged.passUnretained(self).toOpaque(),
            sources: Self.sources,
            font: Self.font,
            formula_fonts: Self.formulaFonts,
            image_size: Self.imageSize,
            bullet_bounds: Self.bulletBounds,
            sized_font: Self.sizedFont,
            splits_ligature: Self.splitsLigature,
            should_continue: Self.shouldContinue,
            make_fragment: Self.makeFragment,
            release: Self.release
        )
    }

    /// Returns the functions that the core calls for a document on the main actor, with a reference
    /// to this object that the document owns.
    func makeDocumentFunctions() -> RmdDocumentCallbacks {
        var layout = functions
        layout.context = Unmanaged.passRetained(self).toOpaque()
        return RmdDocumentCallbacks(
            layout: layout,
            estimated_image_size: Self.estimatedImageSize,
            code_view: Self.codeView,
            appearance: Self.appearance,
            release_context: Self.releaseContext
        )
    }

    /// Returns what the texts of the block of an element share.
    private func block(of request: RmdElementRequest) -> Block? {
        let version = DocumentLayout.BlockVersion(id: request.block, version: request.version)
        guard let style = request.style.map(CoreDocumentStyle.at) else {
            return nil
        }
        let blockStyle = request.is_quoted_row ? style.quotedTable : style.text
        if let block, block.version == version, block.style === blockStyle {
            return block
        }
        let block = Block(version: version, style: blockStyle, fonts: fonts(.none))
        self.block = block
        return block
    }

    /// Starts the text of an element, and returns what the core builds it from.
    ///
    /// - Returns: The sources, or `nil` without a font state for this way of simplifying the text.
    private func start(
        _ request: RmdElementRequest,
        simplification: Simplification
    ) -> RmdTextSources? {
        guard let block = block(of: request),
            let fonts = simplification == .none ? block.fonts : fonts(simplification)
        else {
            return nil
        }
        let style = block.style.simplified(by: simplification)
        let element =
            documentImageRenderer == nil
            ? nil : request.element.flatMap(TextElement.init(copying:))
        start(
            element?.records,
            state: fonts,
            style: style,
            simplification: simplification,
            imageRenderer: element == nil ? nil : documentImageRenderer,
            imageSizes: documentImageSizes
        )
        colors = style.colors
        let runs = codeColors[block.version]?.runs(ofElement: request.index, adding: &colors) ?? []
        setCodeColorRuns(runs)
        return RmdTextSources(
            fonts: fonts.state,
            style: style.pointer,
            code_colors: codeColorRuns.baseAddress,
            code_color_count: codeColorRuns.count,
            shows_images: imageRenderer != nil
        )
    }

    /// Makes what the document keeps for an element that the core laid out, and takes over the text
    /// and the lines of the element.
    ///
    /// - Returns: The element, or `nil` if the core cannot copy it.
    private func laidOutElement(_ laidOut: RmdLaidOutElement) -> LaidOutElement? {
        let request = laidOut.request
        guard let element = request.element.flatMap(TextElement.init(copying:)),
            let block = block(of: request)
        else {
            var (text, fragment) = (laidOut.text, laidOut.fragment)
            _ = rmd_attributed_text_free(&text)
            _ = rmd_layout_fragment_free(&fragment)
            return nil
        }
        if let table = laidOut.table {
            let row = row(laidOut, of: element, in: columns(of: table, in: block), block: block)
            if request.is_in_job {
                row.prepareForDrawing()
            }
            return LaidOutElement(element, layout: row, lineRuns: [row.lines.indices])
        }
        let layout = layout(of: laidOut, element, in: block, width: request.width)
        if request.is_in_job {
            layout.prepareForDrawing()
        }
        return LaidOutElement(
            element,
            layout: layout,
            lineRuns: layout.lineRuns(upTo: DocumentLayout.maximumTileHeight)
        )
    }

    /// Returns the columns of a table, which its rows share.
    private func columns(of table: OpaquePointer, in block: Block) -> TableColumns {
        if let columns = block.columns {
            return columns
        }
        var contents = RmdTableContents()
        _ = rmd_table_measures_contents(table, &contents)
        let columns = TableColumns(contents, padding: block.style.style.table.cellPadding)
        self.block?.columns = columns
        return columns
    }

    /// Makes the layout of a table row in the columns of its table.
    private func row(
        _ laidOut: RmdLaidOutElement,
        of element: TextElement,
        in columns: TableColumns,
        block: Block
    ) -> TableRowLayout {
        let row = element.records.first { $0.kind == .row }
        return TableRowLayout(
            block: layout(
                of: laidOut,
                element,
                in: block,
                width: columns.extent.upperBound,
                columns: columns
            ),
            columns: columns,
            style: block.style.style.table,
            isHeader: row.map { $0.flags & 1 != 0 } ?? false,
            height: laidOut.metrics.height
        )
    }

    /// Makes the layout of the lines of an element, or an empty one when the core refused its text.
    private func layout(
        of laidOut: RmdLaidOutElement,
        _ element: TextElement,
        in block: Block,
        width: CGFloat,
        columns: TableColumns? = nil
    ) -> CoreBlockLayout {
        let simplification = Simplification(laidOut.simplification)
        let keepsStyle = simplification == .none
        let isRow = laidOut.table != nil
        let fragment = laidOut.fragment.flatMap { try? CoreLayoutFragment(taking: $0) }
        let text = laidOut.text.flatMap { text in
            try? CoreAttributedText(
                taking: text,
                colors: isRow && keepsStyle ? block.style.colors : colors,
                images: isRow ? [] : images,
                renderer: isRow ? nil : imageRenderer
            )
        }
        guard let text, let fragment, columns?.widths.isEmpty != true,
            let style = keepsStyle ? block.style : style,
            let fonts = keepsStyle ? block.fonts : state
        else {
            return CoreBlockLayout(emptyWithWidth: width)
        }
        let layout = try? CoreBlockLayout(
            text: text,
            fragment: fragment,
            metrics: laidOut.metrics,
            records: element.records,
            style: style,
            width: width,
            fonts: fonts,
            simplification: simplification,
            columns: columns
        )
        return layout ?? CoreBlockLayout(emptyWithWidth: width)
    }

    /// Returns the size of an image in an element that has only an estimated height.
    private func estimatedSize(
        ofImageAt record: Int,
        in element: OpaquePointer,
        maximumWidth: CGFloat,
        lineHeight: CGFloat,
        textSize: UInt32
    ) -> CGSize? {
        guard let documentImageRenderer, let element = TextElement(copying: element),
            let image = estimatedImage(at: record, in: element)
        else {
            return nil
        }
        let context = MarkdownImageContext(
            maximumWidth: maximumWidth,
            lineHeight: lineHeight,
            dynamicTypeSize: DynamicTypeSize.allCases[Int(textSize)]
        )
        return documentImageRenderer.size(of: image, in: context, with: documentImageSizes)
    }

    /// Returns the image whose record is at a position in an element without a layout.
    ///
    /// The core asks for the images in the order of the text, so each paragraph is read once.
    private func estimatedImage(at record: Int, in element: TextElement) -> MarkdownImage? {
        if let paragraph = estimatedParagraph, paragraph.records.contains(record),
            paragraph.element.contents.records == element.contents.records
        {
            return paragraph.images[record]
        }
        let records = element.records
        let start =
            records[..<record].lastIndex { $0.kind == .paragraph || $0.kind == .heading } ?? 0
        let images = ParagraphImages(under: start, in: records)
        estimatedParagraph = (element, start..<start + Int(records[start].size), images)
        return images[record]
    }
}

extension LayoutCallbacks {
    private static func callbacks(at context: UnsafeMutableRawPointer) -> LayoutCallbacks {
        Unmanaged<LayoutCallbacks>.fromOpaque(context).takeUnretainedValue()
    }

    /// Starts the text of an element, or returns `false` when the text cannot become this simple.
    private static let sources: RmdTextSourcesCallback = { context, element, simplification, out in
        guard let callbacks = context.map(callbacks), let element, let out,
            let sources = callbacks.start(
                element.pointee,
                simplification: Simplification(simplification)
            )
        else {
            return false
        }
        out.pointee = sources
        return true
    }

    /// Adds a font of a formula at another size to the state of the latest text.
    private static let sizedFont: RmdSizedFontCallback = { context, font, pointSize, out in
        guard let callbacks = context.map(callbacks), let out,
            let index = callbacks.state?.sizedFont(of: font, pointSize: CGFloat(pointSize))
        else {
            return false
        }
        out.pointee = index
        return true
    }

    /// Asks Core Text whether it splits a ligature of the latest text.
    private static let splitsLigature: RmdSplitsLigatureCallback = {
        context,
        font,
        text,
        length,
        change in
        guard let state = context.map(callbacks)?.state, let text else {
            return false
        }
        let characters = UnsafeBufferPointer(start: text, count: length)
        return state.splitsLigature(in: characters, at: change, font: font)
    }

    private static let shouldContinue: RmdShouldContinueCallback = { context in
        context.map(callbacks)?.shouldContinue() ?? false
    }

    /// Gives the core an element to keep, which holds no view of the app.
    private static let makeFragment: RmdMakeFragmentCallback = { context, element, byteCount in
        guard let element, let callbacks = context.map(callbacks),
            let laidOut = callbacks.laidOutElement(element.pointee)
        else {
            return nil
        }
        let bytes = laidOut.retainedBytes
        callbacks.byteCount += bytes
        byteCount?.pointee = bytes
        return Unmanaged.passRetained(laidOut).toOpaque()
    }

    /// Releases an element, which any thread may do.
    private static let release: RmdReleaseCallback = { element in
        if let element {
            Unmanaged<LaidOutElement>.fromOpaque(element).release()
        }
    }

    /// Releases the reference that a document has to its answers.
    private static let releaseContext: RmdReleaseCallback = { context in
        if let context {
            Unmanaged<LayoutCallbacks>.fromOpaque(context).release()
        }
    }

    /// Asks the renderer for the size of an image in an element without a layout.
    private static let estimatedImageSize: RmdEstimatedImageSizeCallback = {
        context,
        element,
        image,
        maximumWidth,
        lineHeight,
        textSize,
        width,
        height in
        guard let callbacks = context.map(callbacks), let element, let width, let height,
            let size = callbacks.estimatedSize(
                ofImageAt: image,
                in: element,
                maximumWidth: maximumWidth,
                lineHeight: lineHeight,
                textSize: textSize
            )
        else {
            return false
        }
        width.pointee = size.width
        height.pointee = size.height
        return true
    }

    /// Asks which code blocks a view of the app shows.
    private static let codeView: RmdCodeViewCallback = { context, language, length in
        guard let callbacks = context.map(callbacks) else {
            return RMD_CODE_VIEW_NONE
        }
        let language = language.map { bytes in
            String(decoding: UnsafeBufferPointer(start: bytes, count: length), as: UTF8.self)
        }
        return callbacks.codeView(language)
    }

    /// Numbers the colors of a code block, which the core cannot compare itself.
    private static let appearance: RmdAppearanceCallback = { context, block, version in
        let block = DocumentLayout.BlockVersion(id: block, version: version)
        return context.map(callbacks)?.codeColors[block]?.appearance ?? 0
    }
}

extension CodeColors {
    /// Returns the colors of the lines of an element for the core, and adds the colors that a style
    /// lacks to those that it has.
    fileprivate func runs(ofElement index: Int, adding colors: inout [UIColor]) -> [RmdCodeColor] {
        let count = TextElements.linesPerElement
        let lines = lines.dropFirst(index * count).prefix(count)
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

    /// A number that equal colors share, which is 0 when no line has any.
    fileprivate var appearance: UInt64 {
        guard hasRuns else {
            return 0
        }
        var hasher = Hasher()
        hasher.combine(lines)
        return UInt64(bitPattern: Int64(hasher.finalize()))
    }
}

extension CoreBlockLayout.Simplification {
    /// Creates a value from the core's.
    fileprivate init(_ simplification: RmdSimplification) {
        switch simplification {
        case RMD_SIMPLIFICATION_NONE: self = .none
        case RMD_SIMPLIFICATION_SYSTEM_FONTS: self = .systemFonts
        default: self = .plainText
        }
    }
}
