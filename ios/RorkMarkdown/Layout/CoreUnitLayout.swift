import CRorkMarkdown
import UIKit

/// The lines of a unit as the core stacks them, with what the text on them draws besides its
/// glyphs.
///
/// Distances are in points from the top left corner of the unit, with y growing down. Offsets count
/// UTF-16 code units of the unit's text.
///
/// It is `Sendable`, with its pointers `nonisolated(unsafe)`, because the core never changes a unit
/// layout once it creates it, and every call on one except the free call may run on any thread at
/// the same time as others. ``Values`` hold the layout while they read from it, so `deinit`, which
/// frees it, runs only after the last read has ended.
final class CoreUnitLayout: Sendable {
    /// Some of the values that a layout holds, read in place.
    typealias Values<Element> = CoreValues<CoreUnitLayout, Element>

    /// The layout of a unit without text.
    static let empty = CoreUnitLayout()

    /// What the core gives for the whole unit. ``lines`` and the like read its arrays.
    nonisolated(unsafe) let contents: RmdUnitContents

    private nonisolated(unsafe) let pointer: OpaquePointer?

    private init() {
        let nothing = RmdSpan(start: .infinity, end: -.infinity)
        var contents = RmdUnitContents()
        contents.clear_ink = nothing
        contents.drawn = nothing
        self.contents = contents
        pointer = nil
    }

    /// Takes ownership of a layout from `rmd_unit_layout_create`.
    ///
    /// - Throws: ``CoreFontState/Failure/status(_:)`` if the core does not give what it holds.
    init(taking layout: OpaquePointer) throws(CoreFontState.Failure) {
        var contents = RmdUnitContents()
        let status = rmd_unit_layout_contents(layout, &contents)
        self.contents = contents
        pointer = layout
        guard status == RMD_OK else {
            throw .status(status)
        }
    }

    deinit {
        var pointer = pointer
        if pointer != nil {
            _ = rmd_unit_layout_free(&pointer)
        }
    }

    /// The sizes of the largest ink of a glyph.
    var largestGlyphInk: LargestGlyphInk {
        LargestGlyphInk(
            width: contents.glyph_width,
            height: contents.glyph_height,
            outlineArea: contents.outline_area,
            colorArea: contents.color_area
        )
    }

    /// The lines from top to bottom.
    var lines: Values<RmdUnitLine> {
        Values(owner: self, base: contents.lines, count: contents.line_count)
    }

    /// The backgrounds of the text in the order of the lines.
    var backgrounds: Values<RmdUnitRectangle> {
        Values(owner: self, base: contents.backgrounds, count: contents.background_count)
    }

    /// The rules of the formulas in the order of the lines.
    var formulaRules: Values<RmdUnitRectangle> {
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
    /// reply's source.
    var sourceFormulas: Values<UInt32> {
        Values(owner: self, base: contents.source_formulas, count: contents.source_formula_count)
    }

    /// Returns the display lists of the paragraphs in the order of the text, which keep the layout.
    ///
    /// - Throws: ``CoreFontState/Failure`` if the core does not give a paragraph or gives one that
    ///   breaks the format.
    func paragraphs() throws(CoreFontState.Failure) -> [BlockDrawing.Paragraph] {
        var paragraphs: [BlockDrawing.Paragraph] = []
        paragraphs.reserveCapacity(contents.paragraph_count)
        for index in 0..<contents.paragraph_count {
            var paragraph = RmdUnitParagraph()
            let status = rmd_unit_layout_paragraph(pointer, index, &paragraph)
            guard status == RMD_OK, let displayList = paragraph.display_list else {
                throw .status(status)
            }
            paragraphs.append(
                BlockDrawing.Paragraph(
                    displayList: try CoreDisplayList(displayList, owner: self),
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
    func decorations(onLines lines: Range<Int>, scale: CGFloat) -> [RmdUnitRectangle] {
        guard contents.is_decorated, !lines.isEmpty else {
            return []
        }
        var capacity = 4 * lines.count
        while true {
            var count = 0
            var status = RMD_OK
            let rectangles = [RmdUnitRectangle](unsafeUninitializedCapacity: capacity) {
                buffer,
                initialized in
                status = rmd_unit_layout_decorations(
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

extension RandomAccessCollection where Element == RmdUnitRectangle, Index == Int {
    /// Returns the rectangles on a line, from rectangles in the order of their lines.
    func onLine(_ line: Int) -> SubSequence {
        self[partitioningIndex { $0.line >= line }..<partitioningIndex { $0.line > line }]
    }
}

extension RmdUnitLine {
    /// The bounds of the line's box, without the whitespace at the end of its text.
    var bounds: CGRect {
        CGRect(x: left, y: top, width: width, height: height)
    }

    /// The UTF-16 offset in the unit's text of the line's first character.
    var start: Int { Int(text_start) }

    /// The parts of the line, each as a line group of the paragraph's display list and the index of
    /// the part in it.
    var parts: some Sequence<(group: Int, line: Int)> {
        (0..<Int(part_count)).lazy.map { part in
            (Int(line_group) + part, part == 0 ? Int(line) : 0)
        }
    }
}

extension RmdUnitRectangle {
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
