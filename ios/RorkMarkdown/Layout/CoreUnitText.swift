import CRorkMarkdown
import SwiftUI
import UIKit

/// The text of a unit that the core builds in the look of a style.
///
/// It is `Sendable`, with its pointers `nonisolated(unsafe)`, because the core never changes the
/// text once it creates it, and every call on it except the free call may run on any thread at the
/// same time as others. ``Values`` hold the text while they read from it, so `deinit`, which frees
/// it, runs only after the last read has ended.
final class CoreUnitText: Sendable {
    /// Some of the values that the text holds, read in place.
    typealias Values<Element> = CoreValues<CoreUnitText, Element>

    /// What the core gives for the text. ``runs`` and the like read its arrays.
    nonisolated(unsafe) let contents: RmdUnitTextContents

    /// The colors by the numbers that ``runs`` have for them.
    let colors: [UIColor]

    private nonisolated(unsafe) let pointer: OpaquePointer

    /// Takes ownership of a text from `rmd_unit_text_create`.
    ///
    /// - Throws: ``CoreFontState/Failure/status(_:)`` if the core does not give what it holds.
    init(taking text: OpaquePointer, colors: [UIColor]) throws(CoreFontState.Failure) {
        var contents = RmdUnitTextContents()
        let status = rmd_unit_text_contents(text, &contents)
        self.contents = contents
        self.colors = colors
        pointer = text
        guard status == RMD_OK else {
            throw .status(status)
        }
    }

    deinit {
        var pointer: OpaquePointer? = pointer
        _ = rmd_unit_text_free(&pointer)
    }

    /// The text.
    var string: String {
        withExtendedLifetime(self) {
            let characters = UnsafeBufferPointer(
                start: contents.unit.text,
                count: contents.unit.text_length
            )
            return String(decoding: characters, as: UTF16.self)
        }
    }

    /// The runs in the order of the text.
    var runs: Values<RmdTextRun> {
        Values(owner: self, base: contents.unit.runs, count: contents.unit.run_count)
    }

    /// The styles of the paragraphs in the order of the text.
    var styledParagraphs: Values<RmdStyledParagraphs> {
        Values(
            owner: self,
            base: contents.unit.styled_paragraphs,
            count: contents.unit.styled_paragraph_count
        )
    }

    /// The thematic breaks in the order of the text, one for each shape of the unit.
    var thematicBreaks: Values<RmdThematicBreak> {
        Values(
            owner: self,
            base: contents.thematic_breaks,
            count: contents.thematic_break_count
        )
    }

    /// The shapes in the order of the text.
    var shapes: Values<RmdTextShape> {
        Values(owner: self, base: contents.unit.shapes, count: contents.unit.shape_count)
    }
}

extension CoreFontState {
    /// Where the core finds the fonts of a style during a call.
    private struct StyleFonts {
        let state: CoreFontState
        let fonts: [UIFont]
    }

    /// Builds the text of a unit in the look of a style.
    ///
    /// - Parameters:
    ///   - unit: The unit.
    ///   - style: The style.
    ///   - width: The width in points of the block.
    ///   - wrappingWidth: The width in points that lines break to fit, or infinity for none.
    ///   - inset: The space in points between the left edge of the reply and the block's padding.
    ///   - codeColors: The colors of the lines of a code block.
    ///   - firstCodeLine: The index in the whole code block of the unit's first line.
    ///   - isPlainText: Whether the text gives up its look so that the core takes it.
    /// - Returns: The text, or `nil` for a unit whose text ``BlockText`` builds.
    /// - Throws: ``Failure/status(_:)`` if the core refuses a font.
    func unitText(
        of unit: LayoutUnit,
        style: CoreLayoutStyle,
        width: CGFloat,
        wrappingWidth: CGFloat,
        inset: CGFloat,
        codeColors: CodeColors,
        firstCodeLine: Int,
        isPlainText: Bool
    ) throws(Failure) -> CoreUnitText? {
        var colors = style.colors
        let runs = Self.runs(of: codeColors, from: firstCodeLine, adding: &colors)
        var text: OpaquePointer?
        let status = withUnsafePointer(to: StyleFonts(state: self, fonts: style.fonts)) { fonts in
            runs.withUnsafeBufferPointer { runs in
                var options = RmdUnitTextOptions(
                    width: width,
                    wrapping_width: wrappingWidth,
                    inset: inset,
                    code_colors: runs.baseAddress,
                    code_color_count: runs.count,
                    context: UnsafeMutableRawPointer(mutating: fonts),
                    font: { context, font, out in
                        guard let context, let out else {
                            return false
                        }
                        let fonts = context.assumingMemoryBound(to: StyleFonts.self).pointee
                        guard let index = try? fonts.state.instance(of: fonts.fonts[Int(font)])
                        else {
                            return false
                        }
                        out.pointee = index
                        return true
                    },
                    is_plain_text: isPlainText
                )
                return unit.withPointer { unit in
                    rmd_unit_text_create(state, style.pointer, unit, &options, &text)
                }
            }
        }
        if status == RMD_UNSUPPORTED {
            return nil
        }
        guard status == RMD_OK, let text else {
            throw .status(status)
        }
        return try CoreUnitText(taking: text, colors: colors)
    }

    /// Returns the colors of the lines of a unit for the core, and adds the colors that the style
    /// lacks to `colors`.
    private static func runs(
        of codeColors: CodeColors,
        from firstLine: Int,
        adding colors: inout [UIColor]
    ) -> [RmdCodeColor] {
        let lines = codeColors.lines.dropFirst(firstLine).prefix(LayoutUnits.linesPerUnit)
        guard lines.contains(where: { !$0.isEmpty }) else {
            return []
        }
        var numbers = TextColors(colors)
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
        colors = numbers.colors
        return runs
    }
}
