import Accessibility
import Foundation
@testable import RorkMarkdown
import Testing

/// One example of the math crate's `examples.txt` that shows an accessibility tree or a spoken
/// form.
private struct MathExample: CustomTestStringConvertible, Sendable {
    let line: Int
    let words: [String]
    let tex: String
    let expected: String

    var testDescription: String { "line \(line): \(tex)" }

    static let fence = String(repeating: "`", count: 32)

    static func all(showing kind: String) -> [MathExample] {
        let file = URL(filePath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .appending(path: "crates/rork-markdown-math/tests/examples.txt")
        guard let text = try? String(contentsOf: file, encoding: .utf8) else {
            return []
        }
        let lines = text.components(separatedBy: "\n")
        var examples: [MathExample] = []
        var index = 0
        while index < lines.count {
            let line = lines[index]
            index += 1
            guard line.hasPrefix(fence + " example") else {
                continue
            }
            let start = index
            let words = line.dropFirst(fence.count + 8).split(separator: " ").map(String.init)
            var tex: [String] = []
            while index < lines.count, lines[index] != "." {
                tex.append(lines[index])
                index += 1
            }
            index += 1
            var expected = ""
            while index < lines.count, lines[index] != fence {
                expected += lines[index] + "\n"
                index += 1
            }
            if words.contains(kind) {
                examples.append(
                    MathExample(
                        line: start,
                        words: words,
                        tex: tex.joined(separator: "\n"),
                        expected: expected
                    )
                )
            }
        }
        return examples
    }

    func accessibility() throws -> FormulaAccessibility {
        try FormulaAccessibility(
            content: tex,
            isDisplay: words.contains("display"),
            isClosed: !words.contains("open"),
            showsSource: false
        )
    }
}

/// Writes a tree in the outline that `examples.txt` shows.
private func outline(_ expression: FormulaAccessibility.Expression, depth: Int = 0) -> String {
    let indent = String(repeating: " ", count: depth * 2)
    let inner = String(repeating: " ", count: depth * 2 + 2)
    let list = { (expressions: [FormulaAccessibility.Expression], depth: Int) in
        expressions.map { outline($0, depth: depth) }.joined()
    }
    switch expression {
    case .number(let text):
        return "\(indent)number \(quoted(text))\n"
    case .identifier(let text):
        return "\(indent)identifier \(quoted(text))\n"
    case .operator(let text):
        return "\(indent)operator \(quoted(text))\n"
    case .text(let text):
        return "\(indent)text \(quoted(text))\n"
    case .row(let expressions):
        return "\(indent)row\n" + list(expressions, depth + 1)
    case .fenced(let expressions, let open, let close):
        return "\(indent)fenced \(quoted(open)) \(quoted(close))\n" + list(expressions, depth + 1)
    case .fraction(let numerator, let denominator):
        return "\(indent)fraction\n" + list([numerator, denominator], depth + 1)
    case .root(let radicand, let index):
        return "\(indent)root\n\(inner)index\n" + outline(index, depth: depth + 2)
            + "\(inner)radicand\n" + list(radicand, depth + 2)
    case .subSuperscript(let base, let `subscript`, let superscript):
        return "\(indent)subsuperscript\n\(inner)base\n" + list(base, depth + 2)
            + "\(inner)subscript\n" + list(`subscript`, depth + 2)
            + "\(inner)superscript\n" + list(superscript, depth + 2)
    case .underOver(let base, let under, let over):
        return "\(indent)underover\n\(inner)base\n" + outline(base, depth: depth + 2)
            + "\(inner)under\n" + outline(under, depth: depth + 2)
            + "\(inner)over\n" + outline(over, depth: depth + 2)
    case .table(let rows):
        let cellIndent = String(repeating: " ", count: depth * 2 + 4)
        return "\(indent)table\n"
            + rows.map { cells in
                "\(inner)row\n"
                    + cells.map { "\(cellIndent)cell\n" + list($0, depth + 3) }.joined()
            }.joined()
    }
}

/// Quotes a string as Rust's `Debug` does for the characters that the examples hold.
private func quoted(_ text: String) -> String {
    "\"" + text.replacing("\\", with: "\\\\").replacing("\"", with: "\\\"") + "\""
}

/// Writes a spoken form as Rust's `Debug` writes the math crate's tokens, one to a line.
private func transcript(_ tokens: [FormulaAccessibility.SpokenToken]) -> String {
    tokens.map { token in
        switch token {
        case .symbol(let character):
            let text = String(character)
            return "Symbol('\(text == "'" || text == "\\" ? "\\" + text : text)')\n"
        case .number(let text): return "Number(\(quoted(text)))\n"
        case .name(let text): return "Name(\(quoted(text)))\n"
        case .text(let text): return "Text(\(quoted(text)))\n"
        case .startMatrix(let rows, let columns):
            return "StartMatrix { rows: \(rows), columns: \(columns) }\n"
        case .row(let row): return "Row(\(row))\n"
        case .column(let column): return "Column(\(column))\n"
        default:
            let name = String(describing: token)
            return name.prefix(1).uppercased() + name.dropFirst() + "\n"
        }
    }.joined()
}

@Test(
    "A formula's accessibility tree matches the math crate's examples",
    arguments: MathExample.all(showing: "expression")
)
private func expressionMatchesExample(_ example: MathExample) throws {
    #expect(outline(try example.accessibility().expression) == example.expected)
}

@Test(
    "A formula's spoken form matches the math crate's examples",
    arguments: MathExample.all(showing: "spoken")
)
private func spokenFormMatchesExample(_ example: MathExample) throws {
    #expect(transcript(try example.accessibility().spokenForm) == example.expected)
}

@Test("The examples hold the trees and spoken forms that the tests compare")
func examplesAreFound() {
    #expect(MathExample.all(showing: "expression").count >= 8)
    #expect(MathExample.all(showing: "spoken").count >= 10)
}

@Test("A formula shown as its source or past a limit reads as its source")
func formulaShownAsSourceReadsAsSource() throws {
    let shown = try FormulaAccessibility(
        content: "\\frac{a}{b}",
        isDisplay: false,
        isClosed: true,
        showsSource: true
    )
    let pastLimit = String(repeating: "x", count: 8_193)
    let limited = try FormulaAccessibility(
        content: pastLimit,
        isDisplay: true,
        isClosed: true,
        showsSource: false
    )
    #expect(shown.expression == .row([.text("\\frac{a}{b}")]))
    #expect(shown.spokenForm == [.text("\\frac{a}{b}")])
    #expect(limited.expression == .row([.text(pastLimit)]))
    #expect(limited.spokenForm == [.text(pastLimit)])
}

@Test("An open formula reads the arguments that have arrived")
func openFormulaReadsWhatArrived() throws {
    let accessibility = try FormulaAccessibility(
        content: "\\frac{a}{",
        isDisplay: false,
        isClosed: false,
        showsSource: false
    )
    let fraction = FormulaAccessibility.Expression.fraction(
        numerator: .identifier("a"),
        denominator: .row([])
    )
    #expect(accessibility.expression == .row([fraction]))
    #expect(accessibility.spokenForm == [.startFraction, .symbol("a"), .over, .endFraction])
}

@Test("A tree becomes the AXMathExpression of each of its nodes")
func treeBecomesMathExpression() throws {
    let accessibility = try FormulaAccessibility(
        content: "\\frac{\\sqrt{x}}{y_1}",
        isDisplay: false,
        isClosed: true,
        showsSource: false
    )
    guard case .row(let expressions) = accessibility.expression, let fraction = expressions.first
    else {
        Issue.record("the tree's root is not a row of a fraction")
        return
    }
    let mathExpression = fraction.mathExpression as? AXMathExpressionFraction
    let root = mathExpression?.numeratorExpression as? AXMathExpressionRoot
    let scripts = mathExpression?.denimonatorExpression as? AXMathExpressionSubSuperscript
    #expect(accessibility.expression.mathExpression is AXMathExpressionRow)
    #expect((root?.radicandExpressions.first as? AXMathExpressionIdentifier)?.content == "x")
    #expect((root?.rootIndexExpression as? AXMathExpressionNumber)?.content == "2")
    #expect((scripts?.subscriptExpressions.first as? AXMathExpressionNumber)?.content == "1")
}
