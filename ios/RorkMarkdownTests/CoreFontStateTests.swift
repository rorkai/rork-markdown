import CoreText
import Testing
import UIKit

@testable import RorkMarkdown

/// A font and the text that the core and Core Text shape with it.
struct ShapingSample: CustomTestStringConvertible, Sendable {
    let name: String
    let font: @Sendable () -> UIFont
    let text: String

    var testDescription: String { name }

    static let all: [ShapingSample] =
        [11, 17, 28, 40].map { size in
            ShapingSample(
                name: "the system font at \(Int(size)) points",
                font: { UIFont.systemFont(ofSize: size) },
                text: "Quick brown foxes jump over 0123456789 lazy dogs."
            )
        } + [
            ShapingSample(
                name: "the bold system font",
                font: { UIFont.systemFont(ofSize: 17, weight: .bold) },
                text: "Quick brown foxes jump over 0123456789 lazy dogs."
            ),
            ShapingSample(
                name: "the monospaced system font",
                font: { UIFont.monospacedSystemFont(ofSize: 15, weight: .regular) },
                text: "let total = input.reduce(0, +) * 42"
            ),
            ShapingSample(
                name: "Georgia",
                font: { UIFont(name: "Georgia", size: 17) ?? .systemFont(ofSize: 17) },
                text: "Quick brown foxes jump over 0123456789 lazy dogs."
            ),
        ]
}

@Test(
    "A font from the provider shapes to the glyphs and positions that Core Text gives",
    arguments: ShapingSample.all
)
func providerShapesLikeCoreText(sample: ShapingSample) throws {
    let font = sample.font() as CTFont
    let state = try CoreFontState()
    let instance = try state.add(font)
    let lineGroups = try state.displayList(
        for: sample.text,
        runs: [
            CoreFontState.StyleRun(
                range: 0..<sample.text.utf8.count,
                fontInstance: instance,
                textStyle: 0
            )
        ],
        style: CoreFontState.ParagraphStyle(width: .infinity)
    )
    let core = lineGroups.flatMap { group in
        group.lines.flatMap { line in
            line.runIndices.flatMap { runIndex in
                let run = group.run(at: runIndex)
                return run.glyphIndices.map { index in
                    let glyph = group.glyph(at: index)
                    return (id: glyph.id, x: Double(run.x + glyph.x))
                }
            }
        }
    }
    let line = CTLineCreateWithAttributedString(
        NSAttributedString(string: sample.text, attributes: [.font: font])
    )
    let coreText = (CTLineGetGlyphRuns(line) as? [CTRun] ?? []).flatMap { run in
        let count = CTRunGetGlyphCount(run)
        var glyphs = [CGGlyph](repeating: 0, count: count)
        var positions = [CGPoint](repeating: .zero, count: count)
        CTRunGetGlyphs(run, CFRange(location: 0, length: count), &glyphs)
        CTRunGetPositions(run, CFRange(location: 0, length: count), &positions)
        return zip(glyphs, positions).map { (id: $0, x: Double($1.x)) }
    }
    #expect(core.map(\.id) == coreText.map(\.id))
    let largestDifference = zip(core, coreText).map { abs($0.x - $1.x) }.max() ?? 0
    #expect(largestDifference < 0.01, "A glyph sits \(largestDifference) points from Core Text's.")
}
