import CRorkMarkdown
import UIKit

/// The lines of a fragment as the core stacks them, with what the text on them draws besides its
/// glyphs.
///
/// Distances are in points from the top left corner of the fragment, with y growing down. Offsets
/// count UTF-16 code units of the fragment's text.
///
/// It is `Sendable`, with its pointers `nonisolated(unsafe)`, because the core never changes a
/// layout fragment once it creates it, and every call on one except the free call may run on any
/// thread at the same time as others. ``Values`` hold the layout while they read from it, so
/// `deinit`, which frees it, runs only after the last read has ended.
final class CoreLayoutFragment: Sendable {
    /// Some of the values that a layout holds, read in place.
    typealias Values<Element> = CoreValues<CoreLayoutFragment, Element>

    /// The layout of a fragment without text.
    static let empty = CoreLayoutFragment()

    /// What the core gives for the whole fragment. ``lines`` and the like read its arrays.
    nonisolated(unsafe) let contents: RmdLayoutFragmentContents

    private nonisolated(unsafe) let pointer: OpaquePointer?

    private init() {
        let nothing = RmdSpan(start: .infinity, end: -.infinity)
        var contents = RmdLayoutFragmentContents()
        contents.clear_ink = nothing
        contents.drawn = nothing
        self.contents = contents
        pointer = nil
    }

    /// Takes ownership of a fragment that a job gave.
    ///
    /// - Throws: ``CoreFontState/Failure/status(_:)`` if the core does not give what it holds.
    init(taking fragment: OpaquePointer) throws(CoreFontState.Failure) {
        var contents = RmdLayoutFragmentContents()
        let status = rmd_layout_fragment_contents(fragment, &contents)
        self.contents = contents
        pointer = fragment
        guard status == RMD_OK else {
            throw .status(status)
        }
    }

    deinit {
        var pointer = pointer
        if pointer != nil {
            _ = rmd_layout_fragment_free(&pointer)
        }
    }

    /// The lines from top to bottom.
    var lines: Values<RmdFragmentLine> {
        Values(owner: self, base: contents.lines, count: contents.line_count)
    }

    /// The backgrounds of the text in the order of the lines.
    var backgrounds: Values<RmdFragmentRectangle> {
        Values(owner: self, base: contents.backgrounds, count: contents.background_count)
    }

    /// The rules of the formulas in the order of the lines.
    var formulaRules: Values<RmdFragmentRectangle> {
        Values(owner: self, base: contents.formula_rules, count: contents.formula_rule_count)
    }

    /// Where the links lie, link after link, and each of them line after line.
    var links: Values<RmdTextExtent> {
        Values(owner: self, base: contents.links, count: contents.link_count)
    }

    /// Where the shapes lie, in the order of the text.
    var shapes: Values<RmdTextExtent> {
        Values(owner: self, base: contents.shapes, count: contents.shape_count)
    }

    /// The formulas that lay out as their source, by the offsets of their opening delimiters in the
    /// source text.
    var sourceFormulas: Values<UInt32> {
        Values(owner: self, base: contents.source_formulas, count: contents.source_formula_count)
    }

    /// Returns how far the lines reach to the right, for code that does not wrap.
    ///
    /// - Parameter limit: The right edge of the width that the lines were laid out in. The
    ///   whitespace at the end of a line counts up to it.
    /// - Returns: The right edge of the widest line, or 0 without lines.
    func rightOfLines(upTo limit: CGFloat) -> CGFloat {
        var right = 0.0
        _ = rmd_layout_fragment_right_of_lines(pointer, limit, &right)
        return right
    }

    /// Returns the display lists of the paragraphs in the order of the text, which keep the layout.
    ///
    /// - Throws: ``CoreFontState/Failure/status(_:)`` if the core does not give a paragraph.
    func paragraphs() throws(CoreFontState.Failure) -> [BlockDrawing.Paragraph] {
        var paragraphs: [BlockDrawing.Paragraph] = []
        paragraphs.reserveCapacity(contents.paragraph_count)
        for index in 0..<contents.paragraph_count {
            var paragraph = RmdFragmentParagraph()
            let status = rmd_layout_fragment_paragraph(pointer, index, &paragraph)
            guard status == RMD_OK, let displayList = paragraph.display_list else {
                throw .status(status)
            }
            paragraphs.append(
                BlockDrawing.Paragraph(
                    displayList: CoreDisplayList(displayList, owner: self),
                    start: Int(paragraph.text_start),
                    length: Int(paragraph.text_length)
                )
            )
        }
        return paragraphs
    }

    /// Returns the strikethroughs and the underlines of some lines on a display with `scale` pixels
    /// per point, in the order of the lines, with the strikethroughs of a line before its
    /// underlines.
    ///
    /// The array is a copy that takes no more memory than its rectangles, because a layout can keep
    /// it.
    func decorations(onLines lines: Range<Int>, scale: CGFloat) -> [RmdFragmentRectangle] {
        guard contents.is_decorated, !lines.isEmpty else {
            return []
        }
        var capacity = 4 * lines.count
        while true {
            var count = 0
            var status = RMD_OK
            let rectangles = [RmdFragmentRectangle](unsafeUninitializedCapacity: capacity) {
                buffer,
                initialized in
                status = rmd_layout_fragment_decorations(
                    pointer,
                    lines.lowerBound,
                    lines.count,
                    scale,
                    buffer.baseAddress,
                    buffer.count,
                    &count
                )
                initialized = status == RMD_OK ? Swift.min(count, buffer.count) : 0
            }
            if status != RMD_OK || count <= rectangles.count {
                return rectangles.withUnsafeBufferPointer { Array($0) }
            }
            capacity = count
        }
    }
}

extension RandomAccessCollection where Element == RmdFragmentRectangle, Index == Int {
    /// Returns the rectangles on a line, from rectangles in the order of their lines.
    func onLine(_ line: Int) -> SubSequence {
        self[partitioningIndex { $0.line >= line }..<partitioningIndex { $0.line > line }]
    }
}

extension RmdFragmentLine {
    /// The bounds of the line's box, without the whitespace at the end of its text.
    var bounds: CGRect {
        CGRect(x: left, y: top, width: width, height: height)
    }

    /// The UTF-16 offset in the fragment's text of the line's first character.
    var start: Int { Int(text_start) }

    /// The parts of the line, each as a line group of the paragraph's display list and the index of
    /// the part in it.
    var parts: some Sequence<(group: Int, line: Int)> {
        (0..<Int(part_count)).lazy.map { part in
            (Int(line_group) + part, part == 0 ? Int(line) : 0)
        }
    }
}

extension RmdFragmentRectangle {
    var frame: CGRect {
        CGRect(x: x, y: y, width: width, height: height)
    }
}

extension RmdSpan {
    /// The span, or `nil` when it holds nothing.
    var range: ClosedRange<CGFloat>? {
        start <= end ? start...end : nil
    }
}
