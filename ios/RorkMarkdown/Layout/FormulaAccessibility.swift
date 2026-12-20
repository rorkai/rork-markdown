package import Accessibility
import CRorkMarkdown

/// The accessibility tree and the spoken form of one formula, which the core reads from its TeX.
///
/// A formula that its display list lays out as its source reads as that source, so a screen reader
/// speaks what the reader sees.
package struct FormulaAccessibility: Sendable {
    /// One token of a formula's spoken form, which follows MathSpeak and which a platform turns
    /// into words in the reader's language.
    package enum SpokenToken: Equatable, Sendable {
        /// A character that the platform names, such as `+`, `x` or `α`.
        case symbol(Character)

        /// A number, read as one number.
        case number(String)

        /// An operator name in upright letters, such as `sin` or `lim`, read as a word.
        case name(String)

        /// Text from `\text`, or source that the core could not read, read as written.
        case text(String)

        /// The negation that `\not` puts on the next symbol, which MathSpeak reads as "not".
        case not

        /// The start of a fraction, MathSpeak's `StartFraction`.
        case startFraction

        /// The bar of a fraction between its numerator and its denominator, MathSpeak's "Over".
        case over

        /// The end of a fraction, MathSpeak's `EndFraction`.
        case endFraction

        /// The start of a binomial coefficient, MathSpeak's `StartBinomialOrMatrix`.
        case startBinomial

        /// The point between the two parts of a binomial coefficient, MathSpeak's "Choose".
        case choose

        /// The end of a binomial coefficient, MathSpeak's `EndBinomialOrMatrix`.
        case endBinomial

        /// The index of a root, which comes before the root, MathSpeak's `RootIndex`.
        case rootIndex

        /// The start of a root, MathSpeak's `StartRoot`.
        case startRoot

        /// The end of a root, MathSpeak's `EndRoot`.
        case endRoot

        /// The start of a superscript, MathSpeak's "Superscript".
        case superscript

        /// The start of a subscript, MathSpeak's "Subscript".
        case `subscript`

        /// The return from a script to the level of its base, MathSpeak's "Baseline".
        case baseline

        /// The start of what sits below a base, MathSpeak's "Underscript".
        case underscript

        /// The start of what sits above a base, MathSpeak's "Overscript".
        case overscript

        /// The end of what sits above or below a base, MathSpeak's "Endscripts".
        case endscripts

        /// The start of a base that carries an accent above it, MathSpeak's `ModifyingAbove`.
        case modifyingAbove

        /// The start of a base that carries an accent below it, MathSpeak's `ModifyingBelow`.
        case modifyingBelow

        /// The point between a base and its accent, MathSpeak's "With".
        case with

        /// The start of a matrix of the given size, MathSpeak's `Start 2 By 3 Matrix`.
        case startMatrix(rows: Int, columns: Int)

        /// The end of a matrix, MathSpeak's `EndMatrix`.
        case endMatrix

        /// The start of a set of aligned lines, such as `aligned` or `cases`, MathSpeak's
        /// `StartLayout`.
        case startLayout

        /// The end of a set of aligned lines, MathSpeak's `EndLayout`.
        case endLayout

        /// The start of a row of a matrix or a line of a layout, counted from 1, MathSpeak's
        /// `1st Row`.
        case row(Int)

        /// The start of a cell of a matrix or of cases, counted from 1, MathSpeak's `1st Column`.
        case column(Int)
    }

    /// One node of a formula's accessibility tree, which matches one subclass of
    /// `AXMathExpression`.
    ///
    /// Where an initializer of `AXMathExpression` requires a part that the formula lacks, the tree
    /// already holds what stands for it, which is an empty row for a missing script, limit or
    /// argument and the index `2` for a square root.
    package indirect enum Expression: Equatable, Sendable {
        /// A number, for `AXMathExpressionNumber`.
        case number(String)

        /// An identifier such as a letter, for `AXMathExpressionIdentifier`.
        case identifier(String)

        /// An operator, a delimiter or an accent, for `AXMathExpressionOperator`.
        case `operator`(String)

        /// Text, from `\text` or from source that the core could not read, for
        /// `AXMathExpressionText`.
        case text(String)

        /// A row of expressions, for `AXMathExpressionRow`.
        case row([Expression])

        /// Expressions between two delimiters, for `AXMathExpressionFenced`. A null delimiter is
        /// an empty string.
        case fenced([Expression], open: String, close: String)

        /// A fraction, for `AXMathExpressionFraction`.
        case fraction(numerator: Expression, denominator: Expression)

        /// A root, for `AXMathExpressionRoot`.
        case root(radicand: [Expression], index: Expression)

        /// A base with scripts to its right, for `AXMathExpressionSubSuperscript`.
        case subSuperscript(base: [Expression], subscript: [Expression], superscript: [Expression])

        /// A base with limits or an accent above and below it, for `AXMathExpressionUnderOver`.
        case underOver(base: Expression, under: Expression, over: Expression)

        /// A table, for `AXMathExpressionTable`, as rows of cells of expressions.
        case table([[[Expression]]])
    }

    /// The formula's accessibility tree.
    package let expression: Expression

    /// The formula's spoken form.
    package let spokenForm: [SpokenToken]

    /// Reads the accessibility of a formula.
    ///
    /// - Parameters:
    ///   - content: The formula's TeX, without its delimiters and, for an inline formula, without
    ///     the U+2066 and U+2069 around it in the paragraph's text.
    ///   - isDisplay: Whether the formula is a display formula rather than an inline one.
    ///   - isClosed: Whether the formula's closing delimiter has arrived.
    ///   - showsSource: Whether the formula's display list lays it out as its source, which
    ///     ``CoreDisplayList/formulasShownAsSource()`` says. Such a formula reads as a row of one
    ///     text, its content, even where the core could read a tree from it.
    /// - Throws: ``CoreFontState/Failure/status(_:)`` when the core fails.
    package init(
        content: String,
        isDisplay: Bool,
        isClosed: Bool,
        showsSource: Bool
    ) throws(CoreFontState.Failure) {
        guard !showsSource else {
            expression = .row([.text(content)])
            spokenForm = [.text(content)]
            return
        }
        let source = Array(content.utf8)
        var accessibility: OpaquePointer?
        let status = rmd_formula_accessibility_create(
            source,
            source.count,
            isDisplay,
            isClosed,
            &accessibility
        )
        guard status == RMD_OK else {
            throw .status(status)
        }
        defer { _ = rmd_formula_accessibility_free(&accessibility) }
        var nodes: UnsafePointer<RmdMathExpressionNode>?
        var nodeCount = 0
        var tokens: UnsafePointer<RmdSpokenToken>?
        var tokenCount = 0
        var bytes: UnsafePointer<UInt8>?
        var byteCount = 0
        for status in [
            rmd_formula_accessibility_expression(accessibility, &nodes, &nodeCount),
            rmd_formula_accessibility_spoken_form(accessibility, &tokens, &tokenCount),
            rmd_formula_accessibility_text(accessibility, &bytes, &byteCount),
        ] where status != RMD_OK {
            throw .status(status)
        }
        var reader = Reader(
            nodes: UnsafeBufferPointer(start: nodes, count: nodeCount),
            bytes: UnsafeBufferPointer(start: bytes, count: byteCount)
        )
        expression = reader.expression()
        spokenForm = UnsafeBufferPointer(start: tokens, count: tokenCount).map {
            SpokenToken($0, text: reader.string($0.text_start, $0.text_length))
        }
    }
}

extension FormulaAccessibility.Expression {
    /// The tree as the `AXMathExpression` that an element returns from
    /// `accessibilityMathExpression()`.
    package var mathExpression: AXMathExpression {
        let all = { (expressions: [Self]) in expressions.map(\.mathExpression) }
        return switch self {
        case .number(let content): AXMathExpressionNumber(content: content)
        case .identifier(let content): AXMathExpressionIdentifier(content: content)
        case .operator(let content): AXMathExpressionOperator(content: content)
        case .text(let content): AXMathExpressionText(content: content)
        case .row(let expressions): AXMathExpressionRow(expressions: all(expressions))
        case .fenced(let expressions, let open, let close):
            AXMathExpressionFenced(expressions: all(expressions), open: open, close: close)
        case .fraction(let numerator, let denominator):
            AXMathExpressionFraction(
                numeratorExpression: numerator.mathExpression,
                denimonatorExpression: denominator.mathExpression
            )
        case .root(let radicand, let index):
            AXMathExpressionRoot(
                radicandExpressions: all(radicand),
                rootIndexExpression: index.mathExpression
            )
        case .subSuperscript(let base, let `subscript`, let superscript):
            AXMathExpressionSubSuperscript(
                baseExpression: all(base),
                subscriptExpressions: all(`subscript`),
                superscriptExpressions: all(superscript)
            )
        case .underOver(let base, let under, let over):
            AXMathExpressionUnderOver(
                baseExpression: base.mathExpression,
                underExpression: under.mathExpression,
                overExpression: over.mathExpression
            )
        case .table(let rows):
            AXMathExpressionTable(
                expressions: rows.map { cells in
                    AXMathExpressionTableRow(
                        expressions: cells.map { AXMathExpressionTableCell(expressions: all($0)) }
                    )
                }
            )
        }
    }
}

extension FormulaAccessibility.SpokenToken {
    fileprivate init(_ token: RmdSpokenToken, text: String) {
        let rows = Int(token.rows)
        let columns = Int(token.columns)
        self =
            switch token.kind {
            case RMD_SPOKEN_SYMBOL: .symbol(text.first ?? "\u{FFFD}")
            case RMD_SPOKEN_NUMBER: .number(text)
            case RMD_SPOKEN_NAME: .name(text)
            case RMD_SPOKEN_TEXT: .text(text)
            case RMD_SPOKEN_NOT: .not
            case RMD_SPOKEN_START_FRACTION: .startFraction
            case RMD_SPOKEN_OVER: .over
            case RMD_SPOKEN_END_FRACTION: .endFraction
            case RMD_SPOKEN_START_BINOMIAL: .startBinomial
            case RMD_SPOKEN_CHOOSE: .choose
            case RMD_SPOKEN_END_BINOMIAL: .endBinomial
            case RMD_SPOKEN_ROOT_INDEX: .rootIndex
            case RMD_SPOKEN_START_ROOT: .startRoot
            case RMD_SPOKEN_END_ROOT: .endRoot
            case RMD_SPOKEN_SUPERSCRIPT: .superscript
            case RMD_SPOKEN_SUBSCRIPT: .subscript
            case RMD_SPOKEN_BASELINE: .baseline
            case RMD_SPOKEN_UNDERSCRIPT: .underscript
            case RMD_SPOKEN_OVERSCRIPT: .overscript
            case RMD_SPOKEN_ENDSCRIPTS: .endscripts
            case RMD_SPOKEN_MODIFYING_ABOVE: .modifyingAbove
            case RMD_SPOKEN_MODIFYING_BELOW: .modifyingBelow
            case RMD_SPOKEN_WITH: .with
            case RMD_SPOKEN_START_MATRIX: .startMatrix(rows: rows, columns: columns)
            case RMD_SPOKEN_END_MATRIX: .endMatrix
            case RMD_SPOKEN_START_LAYOUT: .startLayout
            case RMD_SPOKEN_END_LAYOUT: .endLayout
            case RMD_SPOKEN_ROW: .row(rows)
            case RMD_SPOKEN_COLUMN: .column(columns)
            default: .text(text)
            }
    }
}

/// Reads the nodes that the core lends in preorder back into a tree.
///
/// A range that runs past the end of what the core lent reads as empty text, and a node stops
/// reading children where the nodes end, so a reader never touches memory outside what the core
/// lent and does work in proportion to the nodes and the bytes of their text.
private struct Reader {
    let nodes: UnsafeBufferPointer<RmdMathExpressionNode>
    let bytes: UnsafeBufferPointer<UInt8>
    var next = 0

    /// Returns the text at a byte range of what the core lent.
    func string(_ start: UInt32, _ length: UInt32) -> String {
        let start = Int(start)
        let end = start + Int(length)
        guard end <= bytes.count else {
            return ""
        }
        return String(decoding: UnsafeBufferPointer(rebasing: bytes[start..<end]), as: UTF8.self)
    }

    mutating func expression() -> FormulaAccessibility.Expression {
        guard next < nodes.count else {
            return .row([])
        }
        let node = nodes[next]
        next += 1
        let count = Int(node.child_count)
        let content = string(node.text_start, node.text_length)
        switch node.kind {
        case RMD_MATH_EXPRESSION_NUMBER:
            return .number(content)
        case RMD_MATH_EXPRESSION_IDENTIFIER:
            return .identifier(content)
        case RMD_MATH_EXPRESSION_OPERATOR:
            return .operator(content)
        case RMD_MATH_EXPRESSION_ROW:
            return .row(expressions(count))
        case RMD_MATH_EXPRESSION_FENCED:
            let open = delimiter()
            let expressions = expressions(count - 2)
            return .fenced(expressions, open: open, close: delimiter())
        case RMD_MATH_EXPRESSION_FRACTION:
            return .fraction(numerator: expression(), denominator: expression())
        case RMD_MATH_EXPRESSION_ROOT:
            return .root(radicand: list(), index: expression())
        case RMD_MATH_EXPRESSION_SUB_SUPERSCRIPT:
            return .subSuperscript(base: list(), subscript: list(), superscript: list())
        case RMD_MATH_EXPRESSION_UNDER_OVER:
            return .underOver(base: expression(), under: expression(), over: expression())
        case RMD_MATH_EXPRESSION_TABLE:
            return .table(items(count) { $0.tableRow() })
        default:
            return .text(content)
        }
    }

    private mutating func expressions(_ count: Int) -> [FormulaAccessibility.Expression] {
        items(count) { $0.expression() }
    }

    /// Reads at most `count` items, and fewer once the nodes run out.
    private mutating func items<Item>(_ count: Int, _ read: (inout Reader) -> Item) -> [Item] {
        var items: [Item] = []
        while items.count < count, next < nodes.count {
            items.append(read(&self))
        }
        return items
    }

    /// Reads a row that stands for a list, such as a root's radicand, as the list's expressions.
    private mutating func list() -> [FormulaAccessibility.Expression] {
        guard next < nodes.count, nodes[next].kind == RMD_MATH_EXPRESSION_ROW else {
            return [expression()]
        }
        return children()
    }

    /// Reads a row of a table as its cells, each as its expressions.
    private mutating func tableRow() -> [[FormulaAccessibility.Expression]] {
        guard next < nodes.count else {
            return []
        }
        let count = Int(nodes[next].child_count)
        next += 1
        return items(count) { $0.children() }
    }

    /// Reads a node that only groups others, such as a cell of a table, as its children.
    private mutating func children() -> [FormulaAccessibility.Expression] {
        guard next < nodes.count else {
            return []
        }
        let count = Int(nodes[next].child_count)
        next += 1
        return expressions(count)
    }

    /// Reads the operator that holds a delimiter of a fenced node.
    private mutating func delimiter() -> String {
        guard next < nodes.count else {
            return ""
        }
        let node = nodes[next]
        next += 1
        return string(node.text_start, node.text_length)
    }
}
