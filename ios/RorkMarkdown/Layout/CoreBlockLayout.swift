package import UIKit

/// One block laid out by the core at a fixed width, with lines and a height to compare with those
/// that ``BlockLayout`` gives for the same block.
///
/// The layout builds the block's text as ``BlockLayout`` does and hands each paragraph of it to
/// the core with the paragraph's style. It then stacks the paragraphs as TextKit 2 does. A line
/// keeps the space that its paragraph's line spacing adds below it, and a paragraph's spacing
/// before it lies above its first line. The core picks the fonts of characters that the style's
/// fonts cannot show.
///
/// The core keeps the ink of each line of a paragraph clear of the ink of the lines above it, and
/// the layout keeps it clear of the ink of earlier paragraphs by the same rule. A line whose ink
/// would reach into theirs grows by whole points above its glyphs. Ink can still reach past a
/// line's box where it touches no other ink.
///
/// You can build a layout on any thread, but only one thread may use it at a time. Layouts that
/// share a font state can be built at the same time.
package final class CoreBlockLayout {
    /// The width in points of the area that the block fills.
    ///
    /// Lines wrap at this width when ``wrapsLines`` is true.
    package let width: CGFloat

    /// Whether lines wrap at ``width``.
    ///
    /// The lines of a code block at the root of the reply do not wrap. A line wraps only past
    /// ``BlockLayout/maximumUnwrappedWidth``.
    package let wrapsLines: Bool

    /// The height in points, which holds every line.
    ///
    /// It is the lowest bottom of a line rounded up to a whole point. A bottom that passes a whole
    /// point by no more than ``positionError`` of the bottom rounds down to it instead.
    package private(set) var height: CGFloat = 0

    /// The largest error of a position that the core gives, as a fraction of the position.
    ///
    /// The core rounds its positions to `Float` values, so lines that add up to 182 points can
    /// end at 182.0000038, and lines that add up to 41,100 points at 41,100.0016. A line whose
    /// box would end within that error of the top of the next line ends at that top, and a line
    /// whose box would pass the ``height`` by no more than that error ends at the height.
    package static let positionError = CGFloat(Float.ulpOfOne)

    /// The lines from top to bottom.
    package private(set) var lines: [LaidOutLine] = []

    /// The space in points that belongs above the layout when it is one unit of a block and
    /// follows another unit, as ``BlockLayout/leadingSpacing`` gives it.
    package private(set) var leadingSpacing: CGFloat = 0

    /// The distance in points from the top of the layout to where the next unit of the same block
    /// starts, before that unit's ``leadingSpacing``, as ``BlockLayout/advance`` gives it.
    package private(set) var advance: CGFloat = 0

    /// The text as the reader sees it.
    package let text: String

    /// The length of ``text`` in UTF-16 code units.
    package let textLength: Int

    /// The most in points that the ink of a line may reach into the ink of the lines above it
    /// before the line grows, which is the tolerance that the core uses inside a paragraph.
    private static let inkTolerance: CGFloat = 1.0 / 64.0

    private let fonts: CoreFontState
    private let style: LayoutStyle
    private var paragraphs: [Paragraph] = []
    private var lineParts: [[LinePart]] = []

    /// One paragraph of the block's text and the core's layout of it.
    private struct Paragraph {
        var displayList: CoreDisplayList

        /// The UTF-16 offset of the paragraph's first character in ``text``.
        var start: Int

        /// The distance in points from the top of the block to the top of the paragraph's first
        /// line box, before the lines of earlier paragraphs grow to keep their ink apart.
        var top: CGFloat

        /// The line spacing in points that the box of the paragraph's first line holds below the
        /// height that the core gives it, which only an empty paragraph after another has.
        var spacingInFirstLine: CGFloat
    }

    /// The part of a line that one line group holds.
    private struct LinePart {
        var paragraph: Int
        var group: Int
        var line: Int
    }

    /// The characters whose words only a dictionary finds, which the core cannot break lines
    /// between yet.
    ///
    /// Unicode gives the letters and marks of these scripts the line break class SA. The set
    /// holds the Unicode blocks of nine such scripts, among them Thai, Lao and Khmer.
    private static let dictionaryCharacters = CharacterSet(charactersIn: "\u{0E00}"..."\u{0EFF}")
        .union(CharacterSet(charactersIn: "\u{1000}"..."\u{109F}"))
        .union(CharacterSet(charactersIn: "\u{1780}"..."\u{17FF}"))
        .union(CharacterSet(charactersIn: "\u{1950}"..."\u{19FF}"))
        .union(CharacterSet(charactersIn: "\u{1A20}"..."\u{1AAF}"))
        .union(CharacterSet(charactersIn: "\u{A9E0}"..."\u{A9FF}"))
        .union(CharacterSet(charactersIn: "\u{AA60}"..."\u{AADF}"))
        .union(CharacterSet(charactersIn: "\u{11700}"..."\u{1174F}"))

    /// Lays out a block, or returns nil for a block that ``BlockLayout`` has to lay out.
    ///
    /// That is a block whose text holds a script whose words only a dictionary finds, such as
    /// Thai, or a paragraph with more than 256 tabs. So is a block whose text holds U+000B, the
    /// line tabulation, where the core ends a line and TextKit 2 does not.
    ///
    /// - Parameters:
    ///   - block: The block. Its ranges count UTF-16 code units of `source`.
    ///   - source: The reply's source as UTF-16 code units.
    ///   - style: The fonts, colors and spacing of the block.
    ///   - width: The width in points that the text wraps at. A width of 0 or less sets no
    ///     limit, as it does for TextKit 2.
    ///   - fonts: The font state that the core lays out the paragraphs with.
    ///   - children: The positions among the root's children to lay out, as ``LayoutUnits`` splits
    ///     them, or `nil` for the whole block.
    ///   - codeColors: The colors of the lines of a code block. Only a code block at the root
    ///     shows them.
    ///   - firstCodeLine: The index in the whole code block of the first line to lay out.
    /// - Throws: ``CoreFontState/Failure`` if the core refuses a font or a paragraph.
    package init?(
        block: PatchBlock,
        source: SourceSpan,
        style: LayoutStyle,
        width: CGFloat,
        fonts: CoreFontState,
        children: UnitChildren? = nil,
        codeColors: CodeColors = CodeColors(),
        firstCodeLine: Int = 0
    ) throws(CoreFontState.Failure) {
        self.width = width
        self.style = style
        self.fonts = fonts
        wrapsLines = block.records.first?.kind != .code
        let blockText = BlockText(
            block: block,
            source: source,
            style: style,
            width: width,
            children: children,
            codeColors: codeColors,
            firstCodeLine: firstCodeLine
        )
        let string = blockText.string
        text = string.string
        textLength = string.length
        guard
            (text as NSString).rangeOfCharacter(from: Self.dictionaryCharacters).location
                == NSNotFound,
            !text.utf16.contains(0x0B)
        else {
            return nil
        }
        guard try layOutParagraphs(of: blockText) else {
            return nil
        }
        measure()
        leadingSpacing = blockText.leadingSpacing + (paragraphs.isEmpty ? 0 : firstLineSpacing)
    }

    private var firstLineSpacing: CGFloat = 0
    private var lastParagraphSpacing: CGFloat = 0
    private var lineSpacings: [CGFloat] = []

    /// The lowest bottom of the lines up to each index, which grows with the index even where the
    /// short line after a lone U+2028 ends above the line before it.
    private var lineReach: [CGFloat] = []

    /// Returns whether a UTF-16 code unit ends a paragraph, as it does for TextKit 2.
    ///
    /// The block's text separates paragraphs with line feeds. A line of a code block or of raw
    /// HTML can also hold U+2029, the paragraph separator. Other line breaks inside a paragraph
    /// are U+2028, which does not end it.
    private static func endsParagraph(_ unit: unichar) -> Bool {
        unit == 0x0A || unit == 0x2029
    }

    /// The most tabs that the core places on one line, as ``CoreFontState/ParagraphStyle/tabStops``
    /// states.
    private static let maximumTabsOnLine = 256

    /// Returns whether a UTF-16 code unit ends a line, so that a paragraph that holds nothing but
    /// it is empty to TextKit 2.
    ///
    /// These are the characters after which the core adds an empty line at the end of its text,
    /// which leaves out U+000B.
    private static func endsLine(_ unit: unichar) -> Bool {
        switch unit {
        case 0x0A, 0x0C, 0x0D, 0x85, 0x2028, 0x2029: true
        default: false
        }
    }

    /// Returns the UTF-16 ranges of the paragraphs of ``text``, each with the separator that ends
    /// it.
    ///
    /// Text that ends with a separator has no paragraph after it, because the core gives the empty
    /// line that TextKit 2 shows there. Empty text has no paragraphs.
    private func paragraphRanges() -> [NSRange] {
        let characters = text as NSString
        var ranges: [NSRange] = []
        var start = 0
        for offset in 0..<textLength where Self.endsParagraph(characters.character(at: offset)) {
            ranges.append(NSRange(location: start, length: offset + 1 - start))
            start = offset + 1
        }
        if start < textLength {
            ranges.append(NSRange(location: start, length: textLength - start))
        }
        return ranges
    }

    /// Lays out each paragraph with the core and records where it starts.
    ///
    /// Each run of the core's text takes one font, whatever colors the text has, so that a change
    /// of color alone keeps the kerning and the ligatures across it.
    ///
    /// The core gets each paragraph with its separator, so that a line break right before the
    /// separator takes a whole line, as it does in TextKit 2. After a separator that ends its text,
    /// the core adds the empty line that TextKit 2 shows after the last paragraph, which only the
    /// last paragraph keeps. TextKit 2 gives that line a paragraph of its own, so it lies below
    /// the paragraph spacing, except after a paragraph that holds only its separator, where the
    /// core places it as TextKit 2 does.
    ///
    /// TextKit 2 starts an empty paragraph after another at the bottom of the line above, and puts
    /// the line spacing that would lie above it at the bottom of its line instead. A paragraph is
    /// empty when it holds nothing but one character that ends a line. The core places such a
    /// paragraph so only when it sees the paragraph before, so the layout does it here.
    ///
    /// - Returns: False when a paragraph holds more tabs than the core places on one line.
    private func layOutParagraphs(of blockText: BlockText) throws(CoreFontState.Failure) -> Bool {
        let string = blockText.string
        let characters = text as NSString
        var previousBottom: CGFloat = 0
        var previousSpacing: CGFloat = 0
        let ranges = paragraphRanges()
        for (rangeIndex, range) in ranges.enumerated() {
            let start = range.location
            let paragraphStyle =
                string.attribute(.paragraphStyle, at: start, effectiveRange: nil)
                as? NSParagraphStyle ?? NSParagraphStyle.default
            let paragraphText = characters.substring(with: range)
            if paragraphText.utf16.count(where: { $0 == 0x09 }) > Self.maximumTabsOnLine {
                return false
            }
            var fontRuns: [(font: UIFont, end: Int)] = []
            string.enumerateAttribute(.font, in: range) { font, runRange, _ in
                fontRuns.append(
                    (
                        font as? UIFont ?? style.body.font,
                        runRange.location + runRange.length - start
                    )
                )
            }
            var runs: [CoreFontState.StyleRun] = []
            var utf8Offset = 0
            var utf16Offset = 0
            var scalars = paragraphText.unicodeScalars.makeIterator()
            for run in fontRuns {
                let runStart = utf8Offset
                while utf16Offset < run.end, let scalar = scalars.next() {
                    utf16Offset += scalar.utf16.count
                    utf8Offset += scalar.utf8.count
                }
                runs.append(
                    CoreFontState.StyleRun(
                        range: runStart..<utf8Offset,
                        fontInstance: try fonts.instance(of: run.font),
                        textStyle: 0
                    )
                )
            }
            var coreStyle = Self.coreStyle(
                of: paragraphStyle,
                width: !wrapsLines
                    ? BlockLayout.maximumUnwrappedWidth : width > 0 ? width : .infinity
            )
            var displayList = try fonts.displayList(
                for: paragraphText,
                runs: runs,
                style: coreStyle
            )
            if Self.writingDirection(of: displayList) == .rightToLeft,
                paragraphStyle.baseWritingDirection == .natural,
                paragraphStyle.firstLineHeadIndent != 0 || paragraphStyle.headIndent != 0
                    || paragraphStyle.tailIndent != 0
            {
                coreStyle = Self.coreStyle(
                    of: blockText.rightToLeftStyle(of: paragraphStyle),
                    width: coreStyle.width
                )
                displayList = try fonts.displayList(
                    for: paragraphText,
                    runs: runs,
                    style: coreStyle
                )
            }
            let isFirst = paragraphs.isEmpty
            let isEmpty =
                !isFirst && range.length == 1 && Self.endsLine(characters.character(at: start))
            let spacingInFirstLine = isEmpty ? paragraphStyle.lineSpacing : 0
            let top =
                isFirst
                ? 0
                : previousBottom + previousSpacing + paragraphStyle.paragraphSpacingBefore
                    + paragraphStyle.lineSpacing - spacingInFirstLine
            if isFirst {
                firstLineSpacing = paragraphStyle.lineSpacing
            }
            let index = paragraphs.count
            paragraphs.append(
                Paragraph(
                    displayList: displayList,
                    start: start,
                    top: top,
                    spacingInFirstLine: spacingInFirstLine
                )
            )
            var lastBottom = top
            let isLast = rangeIndex == ranges.count - 1
            let endsWithSeparator = Self.endsParagraph(
                characters.character(at: NSMaxRange(range) - 1)
            )
            let lastGroup = displayList.lineGroups.count - 1
            for (groupIndex, group) in displayList.lineGroups.enumerated() {
                for lineIndex in 0..<group.lineCount {
                    let line = group.line(at: lineIndex)
                    var part = LinePart(paragraph: index, group: groupIndex, line: lineIndex)
                    if endsWithSeparator, groupIndex == lastGroup, lineIndex == group.lineCount - 1,
                        line.textRange.isEmpty
                    {
                        guard isLast else {
                            continue
                        }
                        if range.length > 1 {
                            part.paragraph = paragraphs.count
                            paragraphs.append(
                                Paragraph(
                                    displayList: displayList,
                                    start: start,
                                    top: top + paragraphStyle.paragraphSpacing
                                        + paragraphStyle.paragraphSpacingBefore,
                                    spacingInFirstLine: 0
                                )
                            )
                            lineSpacings[lineSpacings.count - 1] =
                                paragraphStyle.lineSpacing + paragraphStyle.paragraphSpacing
                        }
                    }
                    if lineIndex == 0, group.continuesFromPrevious, !lineParts.isEmpty {
                        lineParts[lineParts.count - 1].append(part)
                    } else {
                        lineParts.append([part])
                        lineSpacings.append(paragraphStyle.lineSpacing)
                    }
                    lastBottom = top + CGFloat(line.top) + CGFloat(line.height)
                    if groupIndex == 0, lineIndex == 0 {
                        lastBottom += spacingInFirstLine
                    }
                }
            }
            if !lineSpacings.isEmpty {
                lineSpacings[lineSpacings.count - 1] =
                    paragraphStyle.lineSpacing + paragraphStyle.paragraphSpacing
            }
            previousBottom = lastBottom
            previousSpacing = paragraphStyle.paragraphSpacing
            lastParagraphSpacing = paragraphStyle.paragraphSpacing
        }
        return true
    }

    /// Returns the core's style for a paragraph style that the block's text holds.
    private static func coreStyle(
        of paragraph: NSParagraphStyle,
        width: CGFloat
    ) -> CoreFontState.ParagraphStyle {
        CoreFontState.ParagraphStyle(
            width: width,
            baseWritingDirection: paragraph.baseWritingDirection,
            firstLineHeadIndent: paragraph.firstLineHeadIndent,
            headIndent: paragraph.headIndent,
            tailIndent: paragraph.tailIndent,
            tabStops: paragraph.tabStops.map { stop in
                CoreFontState.TabStop(location: stop.location, alignment: stop.alignment)
            },
            defaultTabInterval: paragraph.defaultTabInterval,
            minimumLineHeight: paragraph.minimumLineHeight,
            lineSpacing: paragraph.lineSpacing
        )
    }

    /// Returns the direction of a paragraph that the core laid out, from its first line.
    private static func writingDirection(of displayList: CoreDisplayList) -> NSWritingDirection {
        guard let group = displayList.lineGroups.first, group.lineCount > 0 else {
            return .leftToRight
        }
        return group.line(at: 0).writingDirection
    }

    private func line(of part: LinePart) -> LineGroup.Line {
        paragraphs[part.paragraph].displayList.lineGroups[part.group].line(at: part.line)
    }

    /// Reads the lines and the height from the core's lines.
    ///
    /// A line of a paragraph grows above its glyphs when its ink would reach into the ink of an
    /// earlier paragraph, as the core grows lines inside a paragraph, and the lines below it move
    /// down by as much. A line whose ink has no height holds no glyphs and never grows.
    private func measure() {
        var typographic: [(bounds: CGRect, baseline: CGFloat)] = []
        var shift: CGFloat = 0
        var lowestInk = -CGFloat.infinity
        var lowestInkAbove = -CGFloat.infinity
        var currentParagraph = -1
        for parts in lineParts {
            if parts[0].paragraph != currentParagraph {
                currentParagraph = parts[0].paragraph
                lowestInkAbove = lowestInk
            }
            let offset = paragraphs[currentParagraph].top + shift
            var left = CGFloat.infinity
            var right = -CGFloat.infinity
            var inkTop = CGFloat.infinity
            var inkBottom = -CGFloat.infinity
            var first: LineGroup.Line?
            for part in parts {
                let line = line(of: part)
                first = first ?? line
                left = min(left, CGFloat(line.left))
                right = max(right, CGFloat(line.right))
                if line.inkBottom > line.inkTop {
                    inkTop = min(inkTop, offset + CGFloat(line.inkTop))
                    inkBottom = max(inkBottom, offset + CGFloat(line.inkBottom))
                }
            }
            guard let first else {
                continue
            }
            if left > right {
                left = 0
                right = 0
            }
            var raise: CGFloat = 0
            if lowestInkAbove - inkTop > Self.inkTolerance {
                raise = (lowestInkAbove - inkTop - Self.inkTolerance).rounded(.up)
            }
            let spacing =
                parts[0].group == 0 && parts[0].line == 0
                ? paragraphs[currentParagraph].spacingInFirstLine : 0
            typographic.append(
                (
                    CGRect(
                        x: left,
                        y: offset + CGFloat(first.top),
                        width: right - left,
                        height: CGFloat(first.height) + raise + spacing
                    ),
                    offset + CGFloat(first.baseline) + raise
                )
            )
            lowestInk = max(lowestInk, inkBottom + raise)
            shift += raise
        }
        lines = typographic.indices.map { index in
            var bounds = typographic[index].bounds
            var bottom = bounds.maxY + lineSpacings[index]
            if index + 1 < typographic.count {
                let nextTop = typographic[index + 1].bounds.minY
                let error = nextTop * Self.positionError
                if bounds.maxY > nextTop + error {
                    bottom = bounds.maxY
                } else if bottom >= nextTop - error {
                    bottom = nextTop
                }
            }
            bounds.size.height = bottom - bounds.minY
            return LaidOutLine(bounds: bounds, baseline: typographic[index].baseline)
        }
        let bottom = lines.map(\.bounds.maxY).max() ?? 0
        let wholeBottom = bottom.rounded(.down)
        height = bottom - wholeBottom <= bottom * Self.positionError ? wholeBottom : wholeBottom + 1
        for index in lines.indices where lines[index].bounds.maxY > height {
            lines[index].bounds.size.height = max(0, height - lines[index].bounds.minY)
        }
        var reach = -CGFloat.infinity
        lineReach = lines.map { line in
            reach = max(reach, line.bounds.maxY)
            return reach
        }
        advance = (typographic.map(\.bounds.maxY).max() ?? 0) + lastParagraphSpacing
    }

    /// Returns the UTF-16 offset in ``text`` of a line's first character.
    ///
    /// The line groups of a line split over several hold its parts in visual order, so the part
    /// that starts the text can come after the others.
    private func start(ofLine index: Int) -> Int {
        let parts = lineParts[index]
        let start = parts.reduce(Int.max) { min($0, line(of: $1).textRange.lowerBound) }
        return paragraphs[parts[0].paragraph].start + start
    }

    /// Returns the UTF-16 range of ``text`` on the lines that overlap a band of heights.
    ///
    /// - Parameter heights: Distances in points from the top of the block.
    /// - Returns: The range from the start of the first line in the band to the end of the last,
    ///   or an empty range when no line overlaps the band. The last line of a paragraph holds the
    ///   separator that ends it.
    package func textRange(onLinesIn heights: Range<CGFloat>) -> Range<Int> {
        let first = lineReach.partitioningIndex { $0 > heights.lowerBound }
        let end = max(first, lines.partitioningIndex { $0.bounds.minY >= heights.upperBound })
        return start(ofLineOrEnd: first)..<start(ofLineOrEnd: end)
    }

    /// Returns the UTF-16 offset of the first character of a line, or ``textLength`` past the
    /// last line.
    private func start(ofLineOrEnd index: Int) -> Int {
        index < lineParts.count ? start(ofLine: index) : textLength
    }
}
