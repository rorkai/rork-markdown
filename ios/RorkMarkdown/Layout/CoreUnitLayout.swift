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
    struct Values<Element>: RandomAccessCollection {
        private let owner: CoreUnitLayout
        private let base: UnsafePointer<Element>?
        let count: Int

        fileprivate init(owner: CoreUnitLayout, base: UnsafePointer<Element>?, count: Int) {
            self.owner = owner
            self.base = base
            self.count = base == nil ? 0 : count
        }

        var startIndex: Int { 0 }
        var endIndex: Int { count }

        subscript(position: Int) -> Element {
            precondition(position >= 0 && position < count)
            return withExtendedLifetime(owner) {
                UnsafeBufferPointer(start: base, count: count)[position]
            }
        }
    }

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

    /// Where the runs with a shape lie, in the order of the text.
    var shapes: Values<RmdTextExtent> {
        Values(owner: self, base: contents.shapes, count: contents.shape_count)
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

extension RmdTextRun {
    /// Keeps the lines around clear of a shape that the host draws over the stretch, in addition
    /// to the shapes that the stretch already holds.
    ///
    /// - Parameters:
    ///   - ascent: The distance in points from the baseline up to the top of the shape.
    ///   - height: The height of the shape in points.
    ///   - isAligned: Whether the top of the shape moves to the nearest whole point of the unit.
    mutating func keepClear(
        ofShapeWithAscent ascent: CGFloat,
        height: CGFloat,
        isAligned: Bool
    ) {
        guard has_shape else {
            has_shape = true
            shape_ascent = ascent
            shape_height = height
            is_shape_aligned = isAligned
            return
        }
        let bottom = min(shape_ascent - shape_height, ascent - height)
        if ascent > shape_ascent {
            shape_ascent = ascent
            is_shape_aligned = isAligned
        }
        shape_height = shape_ascent - bottom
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
