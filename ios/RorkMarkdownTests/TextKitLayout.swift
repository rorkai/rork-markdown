import UIKit

@testable import RorkMarkdown

/// A block laid out by TextKit 2, which the tests compare with the core's layout of the same block.
///
/// The core breaks, stacks and paints lines as TextKit 2 does, so that a reply reads like the rest
/// of an iOS app, whose text TextKit 2 lays out. This layout is the reference for that. It takes
/// the text and the styles that ``CoreBlockLayout`` takes and leaves the rest to TextKit 2, except
/// for the rules, task boxes and bullets, which it places beside TextKit 2's lines. The library
/// itself does not lay out text with TextKit 2.
///
/// Apple can change TextKit 2 in any release of iOS, so a comparison can start to fail on a new one
/// although the core did not change.
final class TextKitLayout {
    /// The width in points that the lines wrap at, except the lines of a code block at the root.
    let width: CGFloat

    /// The width in points of the widest line and the padding after it, which is at least
    /// ``width``.
    private(set) var contentWidth: CGFloat

    /// The height in points, which holds every line and the space that its line height adds.
    private(set) var height: CGFloat = 0

    /// The distance in points from the top to where the next unit of the same block starts.
    private(set) var advance: CGFloat = 0

    /// The lines from top to bottom, each with the line spacing below it that TextKit 2 leaves out
    /// of a line's bounds.
    private(set) var lines: [LaidOutLine] = []

    /// The links in the order of the text.
    private(set) var links: [LinkArea] = []

    let text: String

    private let style: LayoutStyle
    private let contentStorage = NSTextContentStorage()
    private let layoutManager = NSTextLayoutManager()
    private var lineStarts: [LineStart] = []
    private var shapes = BlockShapes()

    /// Where a line and its paragraph start.
    private struct LineStart {
        /// The UTF-16 offset of the line's first character in the text.
        var offset: Int

        /// Whether the line's paragraph runs right to left.
        var isRightToLeft: Bool
    }

    /// Lays out a block.
    ///
    /// - Parameters:
    ///   - block: The block. Its ranges count UTF-16 code units of `source`.
    ///   - source: The reply's source as UTF-16 code units.
    ///   - style: The fonts, colors and spacing of the block.
    ///   - width: The width in points that the text wraps at.
    init(block: PatchBlock, source: SourceSpan, style: LayoutStyle, width: CGFloat) {
        self.width = width
        self.style = style
        contentWidth = width
        let blockText = BlockText(block: block, source: source, style: style, width: width)
        let string = blockText.string
        text = string.string
        Self.breakKoreanBetweenWords(in: string)
        string.fixAttributes(in: NSRange(location: 0, length: string.length))
        let isCode = block.records.first?.kind == .code
        let container = NSTextContainer(
            size: CGSize(
                width: isCode ? CoreBlockLayout.maximumUnwrappedWidth : width,
                height: 0
            )
        )
        container.lineFragmentPadding = 0
        contentStorage.addTextLayoutManager(layoutManager)
        layoutManager.textContainer = container
        contentStorage.attributedString = string
        if directRightToLeftParagraphs(of: string, in: blockText) {
            contentStorage.attributedString = string
        }
        measure()
        if isCode {
            let padding = style.codeBlockPadding.right
            let limit = CoreBlockLayout.maximumUnwrappedWidth - padding
            let end = segments(of: 0..<string.length, type: .standard).map(\.maxX).max() ?? 0
            contentWidth = max(width, (min(end, limit) + padding).rounded(.up))
        }
        placeShapes(of: blockText)
        links = findLinks(in: string)
    }

    /// Returns the UTF-16 range of ``text`` on the lines that overlap a band of heights in points
    /// from the top of the block.
    func textRange(onLinesIn heights: Range<CGFloat>) -> Range<Int> {
        let first = lines.partitioningIndex { $0.bounds.maxY > heights.lowerBound }
        let end = lines.partitioningIndex { $0.bounds.minY >= heights.upperBound }
        return start(ofLine: first)..<start(ofLine: max(first, end))
    }

    /// Returns the UTF-16 offset of the caret position nearest to a point.
    func offset(closestTo point: CGPoint) -> Int {
        let start = layoutManager.documentRange.location
        let selections = layoutManager.textSelectionNavigation.textSelections(
            interactingAt: point,
            inContainerAt: start,
            anchors: [],
            modifiers: [],
            selecting: false,
            bounds: CGRect(x: 0, y: 0, width: contentWidth, height: height)
        )
        return selections.first?.textRanges.first.map {
            contentStorage.offset(from: start, to: $0.location)
        } ?? text.utf16.count
    }

    /// Returns the caret at a UTF-16 offset, 2 points wide and as tall as its line.
    func caretRect(at offset: Int) -> CGRect {
        guard let caret = segments(of: offset..<offset, type: .standard).first,
            let line = lineIndex(around: caret.midY).map({ lines[$0].bounds })
        else {
            let line = lines.last?.bounds ?? .zero
            return CGRect(x: line.maxX, y: line.minY, width: 2, height: line.height)
        }
        return CGRect(x: caret.minX, y: line.minY, width: 2, height: line.height)
    }

    /// Returns the rectangles that a selection of a range of UTF-16 offsets covers, each as tall as
    /// its line and no wider than ``contentWidth``.
    func selectionRects(in range: Range<Int>) -> [UnitSelectionRect] {
        segments(of: range, type: .selection).compactMap { segment in
            guard let index = lineIndex(around: segment.midY) else {
                return nil
            }
            let line = lines[index].bounds
            return UnitSelectionRect(
                rect: CGRect(
                    x: segment.minX,
                    y: line.minY,
                    width: max(0, min(segment.maxX, contentWidth) - segment.minX),
                    height: line.height
                ),
                isRightToLeft: lineStarts[index].isRightToLeft
            )
        }
    }

    /// Draws the block with its top-left corner at the origin of a context whose y axis points
    /// down.
    func draw(in context: CGContext, for traits: UITraitCollection) {
        traits.performAsCurrent {
            layoutManager.enumerateTextLayoutFragments(
                from: layoutManager.documentRange.location,
                options: []
            ) { fragment in
                fragment.draw(at: fragment.layoutFragmentFrame.origin, in: context)
                return true
            }
        }
        for rule in shapes.rules {
            context.setFillColor(rule.color.resolvedColor(with: traits).cgColor)
            context.fill(rule.frame)
        }
        for rectangle in shapes.listMarkers.flatMap(\.rectangles) {
            rectangle.kind.drawMarker(
                in: rectangle.frame,
                color: rectangle.color.resolvedColor(with: traits).cgColor,
                context: context
            )
        }
    }

    /// Returns the UTF-16 offset of the first character of a line, or the length of the text past
    /// the last line.
    private func start(ofLine line: Int) -> Int {
        lineStarts.indices.contains(line) ? lineStarts[line].offset : text.utf16.count
    }

    /// Returns the index of the line at a height, or of the last line below the lines.
    private func lineIndex(around y: CGFloat) -> Int? {
        lines.isEmpty ? nil : min(lines.partitioningIndex { $0.bounds.maxY > y }, lines.count - 1)
    }

    /// Returns the rectangles that TextKit 2 gives a range of UTF-16 offsets.
    private func segments(
        of range: Range<Int>,
        type: NSTextLayoutManager.SegmentType
    ) -> [CGRect] {
        guard
            let start = contentStorage.location(
                layoutManager.documentRange.location,
                offsetBy: range.lowerBound
            ),
            let end = contentStorage.location(start, offsetBy: range.count),
            let textRange = NSTextRange(location: start, end: end)
        else {
            return []
        }
        var segments: [CGRect] = []
        layoutManager.enumerateTextSegments(
            in: textRange,
            type: type,
            options: [.rangeNotRequired]
        ) { _, frame, _, _ in
            segments.append(frame)
            return true
        }
        return segments
    }

    /// Makes TextKit 2 break Korean text between words, as the core always does.
    private static func breakKoreanBetweenWords(in string: NSMutableAttributedString) {
        let whole = NSRange(location: 0, length: string.length)
        string.enumerateAttribute(.paragraphStyle, in: whole) { style, range, _ in
            guard let style = style as? NSParagraphStyle,
                let changed = style.mutableCopy() as? NSMutableParagraphStyle
            else {
                return
            }
            changed.lineBreakStrategy = .hangulWordPriority
            string.addAttribute(.paragraphStyle, value: changed, range: range)
        }
    }

    /// Gives each indented paragraph that TextKit 2 finds to run right to left that direction
    /// explicitly, as ``BlockText/rightToLeftStyle(of:)`` describes.
    ///
    /// - Returns: Whether a paragraph changed, so that the content storage needs the string again.
    private func directRightToLeftParagraphs(
        of string: NSMutableAttributedString,
        in blockText: BlockText
    ) -> Bool {
        var hasChanged = false
        var start = 0
        contentStorage.enumerateTextElements(from: contentStorage.documentRange.location) {
            element in
            guard let paragraph = element as? NSTextParagraph,
                let location = paragraph.elementRange?.location
            else {
                return true
            }
            let length = paragraph.attributedString.length
            defer { start += length }
            guard length > 0,
                let style = string.attribute(.paragraphStyle, at: start, effectiveRange: nil)
                    as? NSParagraphStyle,
                style.baseWritingDirection == .natural,
                style.firstLineHeadIndent != 0 || style.headIndent != 0 || style.tailIndent != 0,
                layoutManager.baseWritingDirection(at: location) == .rightToLeft
            else {
                return true
            }
            string.addAttribute(
                .paragraphStyle,
                value: blockText.rightToLeftStyle(of: style),
                range: NSRange(location: start, length: length)
            )
            hasChanged = true
            return true
        }
        return hasChanged
    }

    /// Reads the lines, the height and the advance from TextKit 2.
    ///
    /// TextKit 2 puts a paragraph's line spacing above each of its lines except the first line of
    /// the layout, and its paragraph spacing below its last line. The box of a line here reaches
    /// down over the spacing below it, up to the next line.
    private func measure() {
        var spacings: [CGFloat] = []
        var paragraphStart = 0
        layoutManager.enumerateTextLayoutFragments(
            from: layoutManager.documentRange.location,
            options: [.ensuresLayout]
        ) { fragment in
            let paragraph = (fragment.textElement as? NSTextParagraph)?.attributedString
            let length = paragraph?.length ?? 0
            let style =
                length == 0
                ? nil
                : paragraph?.attribute(.paragraphStyle, at: 0, effectiveRange: nil)
                    as? NSParagraphStyle
            let lineSpacing = style?.lineSpacing ?? 0
            let paragraphSpacing = style?.paragraphSpacing ?? 0
            let frame = fragment.layoutFragmentFrame
            let isRightToLeft =
                layoutManager.baseWritingDirection(at: fragment.rangeInElement.location)
                == .rightToLeft
            for line in fragment.textLineFragments {
                let bounds = line.typographicBounds.offsetBy(dx: frame.minX, dy: frame.minY)
                lines.append(
                    LaidOutLine(bounds: bounds, baseline: bounds.minY + line.glyphOrigin.y)
                )
                spacings.append(lineSpacing)
                lineStarts.append(
                    LineStart(
                        offset: paragraphStart + line.characterRange.location,
                        isRightToLeft: isRightToLeft
                    )
                )
            }
            advance = (lines.last?.bounds.maxY ?? 0) + paragraphSpacing
            if !spacings.isEmpty {
                spacings[spacings.count - 1] += paragraphSpacing
            }
            paragraphStart += length
            return true
        }
        for index in lines.indices {
            let bounds = lines[index].bounds
            var bottom = bounds.maxY + spacings[index]
            if index + 1 < lines.count {
                bottom = min(bottom, lines[index + 1].bounds.minY)
            }
            lines[index].bounds.size.height = max(bounds.height, bottom - bounds.minY)
        }
        height = (lines.last?.bounds.maxY ?? 0).rounded(.up)
    }

    /// Places the rules of quotes and thematic breaks, the task boxes and the bullets beside the
    /// lines.
    ///
    /// A quote whose paragraphs run in both directions has its rule in parts, one beside each run
    /// of lines that share a direction.
    private func placeShapes(of blockText: BlockText) {
        for quote in blockText.quotes where quote.range.length > 0 {
            let range = Range(quote.range) ?? 0..<0
            let last = line(containing: range.upperBound - 1)
            var start = line(containing: range.lowerBound)
            for end in start...last {
                let isRightToLeft = lineStarts[start].isRightToLeft
                guard end == last || lineStarts[end + 1].isRightToLeft != isRightToLeft else {
                    continue
                }
                let top = lines[start].bounds.minY
                let bottom = quote.isOpen && end == last ? height : lines[end].bounds.maxY
                let rule = CGRect(
                    x: isRightToLeft ? width - quote.inset - style.quoteRuleWidth : quote.inset,
                    y: top,
                    width: style.quoteRuleWidth,
                    height: bottom - top
                )
                shapes.add(
                    TextRectangle(kind: .rule, frame: rule, color: style.quoteRuleColor),
                    onLines: start...end,
                    of: lines.count
                )
                start = end + 1
            }
        }
        for thematicBreak in blockText.thematicBreaks {
            let index = line(containing: thematicBreak.location)
            guard let frame = frame(of: thematicBreak.location..<thematicBreak.location + 1)
            else {
                continue
            }
            shapes.add(
                style.rule(
                    of: thematicBreak,
                    after: frame.minX...frame.maxX,
                    baseline: lines[index].baseline,
                    width: width,
                    isRightToLeft: lineStarts[index].isRightToLeft
                ),
                onLines: index...index,
                of: lines.count
            )
        }
        shapes.listMarkers = blockText.listMarkers.compactMap { marker in
            let index = line(containing: marker.range.lowerBound)
            guard let frame = frame(of: marker.range) else {
                return nil
            }
            return marker.list.marker(
                marker,
                at: frame.minX...frame.maxX,
                baseline: lines[index].baseline,
                line: index,
                isRightToLeft: lineStarts[index].isRightToLeft
            )
        }
    }

    /// Returns the index of the line that holds a UTF-16 offset.
    private func line(containing offset: Int) -> Int {
        max(0, lineStarts.partitioningIndex { $0.offset > offset } - 1)
    }

    /// Returns the smallest rectangle around the characters of a range, or `nil` when TextKit 2
    /// gives them none.
    private func frame(of range: Range<Int>) -> CGRect? {
        let segments = segments(of: range, type: .standard)
        return segments.first.map { segments.dropFirst().reduce($0) { $0.union($1) } }
    }

    private func findLinks(in string: NSAttributedString) -> [LinkArea] {
        var links: [LinkArea] = []
        string.enumerateAttribute(
            .markdownLinkDestination,
            in: NSRange(location: 0, length: string.length)
        ) { value, range, _ in
            guard let destination = value as? String, let characters = Range(range) else {
                return
            }
            links.append(
                LinkArea(
                    destination: destination,
                    text: string.attributedSubstring(from: range).string,
                    range: characters,
                    frames: segments(of: characters, type: .standard)
                )
            )
        }
        return links
    }
}
