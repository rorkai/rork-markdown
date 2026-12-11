import CoreText
package import UIKit

/// One line of a laid-out block, in the block's coordinates.
package struct LaidOutLine: Equatable, Sendable {
    /// The line's box, with the space that its line height adds above and below the glyphs.
    ///
    /// The boxes of consecutive lines in one paragraph touch.
    package var bounds: CGRect

    /// The distance in points from the top of the block to the line's baseline.
    package var baseline: CGFloat
}

/// One block laid out by TextKit 2 at a fixed width, ready to draw.
///
/// You can build and draw a layout on any thread, but only one thread may use it at a time. Each
/// layout owns its TextKit objects and shares nothing with other layouts, so many layouts can be
/// built at once. The time to build one grows with the length of the block's text.
///
/// TextKit sizes a line only from the fonts in its text. Before layout, each character that the
/// style's font cannot show gets the font that the system draws it with. Glyphs from those fonts,
/// and combining marks, can still reach beyond their line, so the layout measures the ink of each
/// paragraph that holds them. If the ink reaches past a line, the paragraph gets taller lines. No
/// ink then reaches into the next line or above or below the block.
package final class BlockLayout {
    /// The width in points that the text wraps at.
    package let width: CGFloat

    /// The height in points, which holds every line and its ink.
    package private(set) var height: CGFloat = 0

    /// The lines from top to bottom.
    package private(set) var lines: [LaidOutLine] = []

    /// The rectangle that drawing the block may paint, in the block's coordinates.
    ///
    /// It spans the block's height and can reach a few points past its sides, where glyphs at the
    /// start or end of a line hang beyond their advance.
    package private(set) var drawingBounds: CGRect = .zero

    private let style: LayoutStyle
    private let contentStorage = NSTextContentStorage()
    private let layoutManager = NSTextLayoutManager()
    private var lineFragments: [(fragment: NSTextLayoutFragment, index: Int)] = []
    private var quoteRules: [CGRect] = []
    private var taskBoxes: [(frame: CGRect, isChecked: Bool)] = []

    /// Lays out a block.
    ///
    /// - Parameters:
    ///   - block: The block. Its ranges count UTF-16 code units of `source`.
    ///   - source: The reply's source as UTF-16 code units.
    ///   - style: The fonts, colours and spacing of the block.
    ///   - width: The width in points that the text wraps at.
    package init(block: PatchBlock, source: [UInt16], style: LayoutStyle, width: CGFloat) {
        self.width = width
        self.style = style
        let text = BlockText(block: block, source: source, style: style)
        let string = text.string
        let fullRange = NSRange(location: 0, length: string.length)
        var styleFonts: Set<String> = []
        string.enumerateAttribute(.font, in: fullRange) { font, _, _ in
            if let font = font as? UIFont {
                styleFonts.insert(font.fontName)
            }
        }
        string.fixAttributes(in: fullRange)
        let inkChecked = Self.paragraphsToCheckForInk(in: string, styleFonts: styleFonts)
        let container = NSTextContainer(size: CGSize(width: width, height: 0))
        container.lineFragmentPadding = 0
        contentStorage.addTextLayoutManager(layoutManager)
        layoutManager.textContainer = container
        contentStorage.attributedString = string
        layoutManager.ensureLayout(for: layoutManager.documentRange)
        for _ in 0..<2 where !inkChecked.isEmpty {
            guard raiseLinesToHoldInk(of: string, in: inkChecked) else {
                break
            }
            contentStorage.attributedString = string
            layoutManager.ensureLayout(for: layoutManager.documentRange)
        }
        measure()
        placeDecorations(text)
    }

    /// Draws the block with its top-left corner at the origin of a context.
    ///
    /// The context's y axis points down, as in a UIKit drawing context. Dynamic colours resolve
    /// with `traits`, so the same layout draws in light and dark appearance.
    ///
    /// - Parameters:
    ///   - context: The context to draw into.
    ///   - traits: The traits that dynamic colours resolve with.
    package func draw(in context: CGContext, for traits: UITraitCollection) {
        traits.performAsCurrent {
            layoutManager.enumerateTextLayoutFragments(
                from: layoutManager.documentRange.location,
                options: []
            ) { fragment in
                fragment.draw(at: fragment.layoutFragmentFrame.origin, in: context)
                return true
            }
        }
        drawDecorations(in: context, for: traits, between: 0, and: height)
    }

    /// Draws some of the block's lines, with the parts of quote rules and task boxes beside them.
    ///
    /// Each line draws where ``draw(in:for:)`` draws it, so a tall block can draw only the lines
    /// that are on screen.
    ///
    /// - Parameters:
    ///   - range: The indices in ``lines`` to draw. Indices outside ``lines`` draw nothing.
    ///   - context: The context to draw into, with its y axis pointing down.
    ///   - traits: The traits that dynamic colours resolve with.
    package func draw(lines range: Range<Int>, in context: CGContext, for traits: UITraitCollection)
    {
        let range = range.clamped(to: lineFragments.indices)
        guard let first = range.first, let last = range.last else {
            return
        }
        traits.performAsCurrent {
            for position in range {
                let (fragment, index) = lineFragments[position]
                let line = fragment.textLineFragments[index]
                let frame = fragment.layoutFragmentFrame
                let origin = CGPoint(
                    x: frame.minX + line.typographicBounds.minX,
                    y: frame.minY + line.typographicBounds.minY
                )
                line.draw(at: origin, in: context)
            }
        }
        let bottom = last + 1 < lines.count ? lines[last + 1].bounds.minY : height
        drawDecorations(
            in: context,
            for: traits,
            between: Self.pixelAligned(first == 0 ? 0 : lines[first].bounds.minY, in: context),
            and: Self.pixelAligned(bottom, in: context)
        )
    }

    /// Returns a y coordinate moved to the nearest pixel boundary of a context, so that the
    /// decorations of consecutive line ranges meet without overlapping pixels.
    private static func pixelAligned(_ y: CGFloat, in context: CGContext) -> CGFloat {
        let device = context.convertToDeviceSpace(CGPoint(x: 0, y: y))
        return context.convertToUserSpace(CGPoint(x: device.x, y: device.y.rounded())).y
    }

    private func drawDecorations(
        in context: CGContext,
        for traits: UITraitCollection,
        between top: CGFloat,
        and bottom: CGFloat
    ) {
        context.setFillColor(style.quoteRuleColor.resolvedColor(with: traits).cgColor)
        for rule in quoteRules {
            let visible = rule.intersection(
                CGRect(x: rule.minX, y: top, width: rule.width, height: bottom - top)
            )
            if !visible.isEmpty {
                context.fill(visible)
            }
        }
        for box in taskBoxes where box.frame.midY >= top && box.frame.midY < bottom {
            drawTaskBox(box.frame, isChecked: box.isChecked, in: context, for: traits)
        }
    }

    private func drawTaskBox(
        _ frame: CGRect,
        isChecked: Bool,
        in context: CGContext,
        for traits: UITraitCollection
    ) {
        let box = style.taskBox
        let radius = min(box.cornerRadius, frame.width / 2)
        let outline = CGPath(
            roundedRect: isChecked ? frame : frame.insetBy(dx: 0.5, dy: 0.5),
            cornerWidth: radius,
            cornerHeight: radius,
            transform: nil
        )
        context.saveGState()
        context.addPath(outline)
        guard isChecked else {
            context.setStrokeColor(box.borderColor.resolvedColor(with: traits).cgColor)
            context.setLineWidth(1)
            context.strokePath()
            context.restoreGState()
            return
        }
        context.setFillColor(box.fillColor.resolvedColor(with: traits).cgColor)
        context.fillPath()
        let check = CGMutablePath()
        check.move(to: CGPoint(x: frame.minX + frame.width * 0.27, y: frame.midY))
        check.addLine(
            to: CGPoint(x: frame.minX + frame.width * 0.44, y: frame.maxY - frame.height * 0.29)
        )
        check.addLine(
            to: CGPoint(x: frame.maxX - frame.width * 0.25, y: frame.minY + frame.height * 0.3)
        )
        context.addPath(check)
        context.setStrokeColor(box.checkColor.resolvedColor(with: traits).cgColor)
        context.setLineWidth(max(1.5, frame.width / 8))
        context.setLineCap(.round)
        context.setLineJoin(.round)
        context.strokePath()
        context.restoreGState()
    }

    /// Reads the lines and the height from TextKit.
    ///
    /// TextKit leaves a line's spacing out of its bounds and adds none after the last line, so
    /// each line's box here reaches down by its paragraph's line spacing, up to the next line.
    private func measure() {
        var typographic: [(bounds: CGRect, baseline: CGFloat, spacing: CGFloat)] = []
        var lineFragments: [(fragment: NSTextLayoutFragment, index: Int)] = []
        var surface = CGRect(x: 0, y: 0, width: width, height: 0)
        layoutManager.enumerateTextLayoutFragments(
            from: layoutManager.documentRange.location,
            options: [.ensuresLayout]
        ) { fragment in
            let frame = fragment.layoutFragmentFrame
            surface = surface.union(
                fragment.renderingSurfaceBounds.offsetBy(dx: frame.minX, dy: frame.minY)
            )
            let spacing = Self.paragraphStyle(of: fragment)?.lineSpacing ?? 0
            for (index, line) in fragment.textLineFragments.enumerated() {
                lineFragments.append((fragment, index))
                let bounds = line.typographicBounds.offsetBy(dx: frame.minX, dy: frame.minY)
                typographic.append((bounds, bounds.minY + line.glyphOrigin.y, spacing))
            }
            return true
        }
        lines = typographic.indices.map { index in
            var bounds = typographic[index].bounds
            var bottom = bounds.maxY + typographic[index].spacing
            if index + 1 < typographic.count {
                bottom = min(bottom, typographic[index + 1].bounds.minY)
            }
            bounds.size.height = max(bounds.height, bottom - bounds.minY)
            return LaidOutLine(bounds: bounds, baseline: typographic[index].baseline)
        }
        self.lineFragments = lineFragments
        height = (lines.last?.bounds.maxY ?? 0).rounded(.up)
        drawingBounds = CGRect(
            x: min(0, surface.minX),
            y: 0,
            width: max(width, surface.maxX) - min(0, surface.minX),
            height: height
        )
    }

    private static func paragraphStyle(of fragment: NSTextLayoutFragment) -> NSParagraphStyle? {
        guard let paragraph = fragment.textElement as? NSTextParagraph,
            paragraph.attributedString.length > 0
        else {
            return nil
        }
        return paragraph.attributedString.attribute(.paragraphStyle, at: 0, effectiveRange: nil)
            as? NSParagraphStyle
    }

    /// Returns the UTF-16 ranges of the paragraphs that hold a combining mark or a character
    /// drawn in a font that the style did not ask for.
    private static func paragraphsToCheckForInk(
        in string: NSAttributedString,
        styleFonts: Set<String>
    ) -> [NSRange] {
        var fallbackRuns: [NSRange] = []
        string.enumerateAttribute(
            .font,
            in: NSRange(location: 0, length: string.length)
        ) { font, range, _ in
            if let font = font as? UIFont, !styleFonts.contains(font.fontName) {
                fallbackRuns.append(range)
            }
        }
        var paragraphs: [NSRange] = []
        var nextRun = 0
        let text = string.string as NSString
        text.enumerateSubstrings(
            in: NSRange(location: 0, length: text.length),
            options: [.byParagraphs, .substringNotRequired]
        ) { _, range, _, _ in
            let hasFallback = Self.advance(&nextRun, in: fallbackRuns, toOverlap: range)
            if hasFallback || hasMarks(text.substring(with: range)) {
                paragraphs.append(range)
            }
        }
        return paragraphs
    }

    /// How far in points antialiasing can paint beyond a glyph's outline, which is one pixel at
    /// a scale of 2.
    private static let antialiasing: CGFloat = 0.5

    /// Moves an index past the ranges that end before `range` starts and returns whether the
    /// range at the index then overlaps `range`.
    ///
    /// The ranges are sorted and do not overlap, and the calls come in order of `range`, so a
    /// whole pass costs time in proportion to the number of ranges.
    private static func advance(
        _ index: inout Int,
        in ranges: [NSRange],
        toOverlap range: NSRange
    ) -> Bool {
        while index < ranges.count, NSMaxRange(ranges[index]) <= range.location {
            index += 1
        }
        return index < ranges.count && NSIntersectionRange(ranges[index], range).length > 0
    }

    private static func hasMarks(_ text: String) -> Bool {
        text.unicodeScalars.contains { scalar in
            switch scalar.properties.generalCategory {
            case .nonspacingMark, .enclosingMark:
                true
            default:
                false
            }
        }
    }

    /// Gives each checked paragraph whose ink reaches past its lines enough space above and below
    /// its glyphs to hold the ink.
    ///
    /// The ink comes from Core Text, which TextKit shapes lines with. The measuring tests compare
    /// the result with what TextKit draws.
    ///
    /// - Parameters:
    ///   - string: The block's text, whose paragraph styles change.
    ///   - paragraphs: The UTF-16 ranges of the paragraphs to check.
    /// - Returns: Whether any paragraph changed, in which case the text needs a new layout.
    private func raiseLinesToHoldInk(
        of string: NSMutableAttributedString,
        in paragraphs: [NSRange]
    ) -> Bool {
        guard
            let measuring = CGContext(
                data: nil,
                width: 1,
                height: 1,
                bitsPerComponent: 8,
                bytesPerRow: 4,
                space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            )
        else {
            return false
        }
        var changes: [(range: NSRange, minimum: CGFloat, below: CGFloat)] = []
        var nextParagraph = 0
        let documentStart = layoutManager.documentRange.location
        layoutManager.enumerateTextLayoutFragments(from: documentStart, options: [.ensuresLayout]) {
            fragment in
            guard let elementRange = fragment.textElement?.elementRange else {
                return true
            }
            let range = NSRange(
                location: contentStorage.offset(from: documentStart, to: elementRange.location),
                length: contentStorage.offset(
                    from: elementRange.location,
                    to: elementRange.endLocation
                )
            )
            guard Self.advance(&nextParagraph, in: paragraphs, toOverlap: range) else {
                return true
            }
            let spacing = Self.paragraphStyle(of: fragment)?.lineSpacing ?? 0
            var minimum: CGFloat = 0
            var below: CGFloat = 0
            for line in fragment.textLineFragments {
                let text = line.attributedString.attributedSubstring(from: line.characterRange)
                let ctLine = CTLineCreateWithAttributedString(text as CFAttributedString)
                let outline = CTLineGetImageBounds(ctLine, measuring)
                guard !outline.isNull else {
                    continue
                }
                let ink = outline.insetBy(dx: 0, dy: -Self.antialiasing)
                var ascent: CGFloat = 0
                var descent: CGFloat = 0
                var leading: CGFloat = 0
                CTLineGetTypographicBounds(ctLine, &ascent, &descent, &leading)
                let origin = line.glyphOrigin.y
                if ink.maxY > origin {
                    minimum = max(minimum, ink.maxY + descent)
                }
                let room = line.typographicBounds.height - origin + spacing
                below = max(below, -ink.minY - room)
            }
            if minimum > 0 || below > 0 {
                changes.append((range, minimum, max(0, below)))
            }
            return true
        }
        var hasChanged = false
        for change in changes {
            guard
                let current = string.attribute(
                    .paragraphStyle,
                    at: change.range.location,
                    effectiveRange: nil
                ) as? NSParagraphStyle,
                let paragraph = current.mutableCopy() as? NSMutableParagraphStyle
            else {
                continue
            }
            paragraph.minimumLineHeight = max(
                paragraph.minimumLineHeight,
                change.minimum.rounded(.up)
            )
            if change.below > 0 {
                paragraph.lineSpacing = (paragraph.lineSpacing + change.below).rounded(.up)
            }
            guard paragraph != current else {
                continue
            }
            hasChanged = true
            string.addAttribute(.paragraphStyle, value: paragraph, range: change.range)
        }
        return hasChanged
    }

    private func placeDecorations(_ text: BlockText) {
        quoteRules = text.quotes.compactMap { quote in
            guard let extent = verticalExtent(of: quote.range) else {
                return nil
            }
            let x =
                isRightToLeft(at: quote.range.location)
                ? width - quote.inset - style.quoteRuleWidth : quote.inset
            return CGRect(x: x, y: extent.minY, width: style.quoteRuleWidth, height: extent.height)
        }
        taskBoxes = text.taskBoxes.compactMap { task in
            let range = NSRange(location: task.location, length: 1)
            guard let segment = segmentFrame(of: range),
                let line = lines.first(where: { $0.bounds.maxY > segment.midY })
            else {
                return nil
            }
            let side = style.taskBox.side
            let font =
                contentStorage.attributedString?.attribute(
                    .font,
                    at: task.location,
                    effectiveRange: nil
                ) as? UIFont
            let center = line.baseline - (font?.xHeight ?? side) / 2
            let x = isRightToLeft(at: task.location) ? segment.maxX - side : segment.minX
            let frame = CGRect(x: x, y: (center - side / 2).rounded(), width: side, height: side)
            return (frame, task.isChecked)
        }
    }

    private func textRange(_ range: NSRange) -> NSTextRange? {
        let documentStart = layoutManager.documentRange.location
        guard let start = contentStorage.location(documentStart, offsetBy: range.location),
            let end = contentStorage.location(start, offsetBy: range.length)
        else {
            return nil
        }
        return NSTextRange(location: start, end: end)
    }

    /// Returns the frame of the text in a UTF-16 range, in the block's coordinates.
    private func segmentFrame(of range: NSRange) -> CGRect? {
        guard let textRange = textRange(range) else {
            return nil
        }
        var frame: CGRect?
        layoutManager.enumerateTextSegments(in: textRange, type: .standard, options: []) {
            _,
            segment,
            _,
            _ in
            frame = frame.map { $0.union(segment) } ?? segment
            return true
        }
        return frame
    }

    /// Returns the span from the top of the first line to the bottom of the last line that hold
    /// text from a UTF-16 range.
    private func verticalExtent(of range: NSRange) -> CGRect? {
        guard let frame = segmentFrame(of: range) else {
            return nil
        }
        let covered = lines.filter { $0.bounds.maxY > frame.minY && $0.bounds.minY < frame.maxY }
        guard let top = covered.first?.bounds.minY, let bottom = covered.last?.bounds.maxY else {
            return frame
        }
        return CGRect(x: frame.minX, y: top, width: frame.width, height: bottom - top)
    }

    private func isRightToLeft(at offset: Int) -> Bool {
        guard let range = textRange(NSRange(location: offset, length: 0)) else {
            return false
        }
        return layoutManager.baseWritingDirection(at: range.location) == .rightToLeft
    }
}
