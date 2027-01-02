import Foundation

/// A text as VoiceOver reads it, with each formula in words and each image as its alternative text.
struct AccessibilityText {
    private let characters: NSString

    /// The formulas in the order of the text.
    let formulas: [FormulaAttachment]

    /// The images in the order of the text.
    let images: [ImageAttachment]

    /// The length of the text in UTF-16 code units, where each formula that is typeset counts as
    /// its TeX between two directional isolates.
    var length: Int { characters.length }

    /// Creates the text of a layout.
    init(_ layout: any LayoutFragment) {
        characters = layout.text as NSString
        formulas = layout.formulas
        images = layout.images
    }

    /// Creates the text of a table cell without laying out its row, or `nil` if the row has no such
    /// cell.
    ///
    /// Every image is its alternative text.
    ///
    /// - Parameters:
    ///   - column: The index of the cell's column.
    ///   - element: An element of a table, which holds the table's record and one row.
    ///   - style: The style of the text.
    init?(ofColumn column: Int, in element: TextElement, style: CoreLayoutStyle) {
        let records = element.records
        guard let row = records.firstIndex(where: { $0.kind == .row }),
            let cell = records.children(of: row).dropFirst(column).first
        else {
            return nil
        }
        let text = CoreFontState.simplifyingOnFailure { fonts, simplification in
            try fonts.attributedText(
                of: ElementRecords(cell: cell, ofRow: row, in: element),
                style: style.simplified(by: simplification),
                width: 0,
                wrappingWidth: .infinity,
                simplification: simplification
            )
        }
        guard let text else {
            return nil
        }
        characters = TableRowLayout.shownText(of: text.string) as NSString
        formulas = text.formulas.map(\.formula)
        images = []
    }

    /// Returns what VoiceOver reads for a range of the text, with a space where the words of a
    /// formula would run into a word beside them.
    ///
    /// - Parameters:
    ///   - range: The UTF-16 offsets of the range.
    ///   - language: Returns the language that formulas read in. A range without a formula does not
    ///     call it.
    /// - Returns: The words without white space at either end.
    func words(
        in range: Range<Int>,
        formulaLanguage language: () -> FormulaAccessibility.Language
    ) -> String {
        var words = ""
        func append(_ part: String) {
            if let last = words.last, let first = part.first,
                last.isLetter || last.isNumber, first.isLetter || first.isNumber
            {
                words += " "
            }
            words += part
        }
        var end = range.lowerBound
        for formula in formulas.touching(range) {
            append(describedText(in: end..<max(end, formula.range.lowerBound)))
            append(label(of: formula, in: language()))
            end = formula.range.upperBound
        }
        append(describedText(in: end..<max(end, range.upperBound)))
        return words.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Returns whether a range is one whole formula and nothing else.
    func isFormula(_ range: Range<Int>) -> Bool {
        formulas.touching(range).first?.range == range
    }

    /// Returns whether a range holds images and nothing else but white space.
    func holdsOnlyImages(_ range: Range<Int>) -> Bool {
        !images.within(range).isEmpty
            && characters.rangeOfCharacter(
                from: Self.imagesAndSpaces.inverted,
                options: [],
                range: NSRange(range)
            ).location == NSNotFound
    }

    private static let imagesAndSpaces = CharacterSet.whitespacesAndNewlines
        .union(CharacterSet(charactersIn: "\u{FFFC}"))

    private func describedText(in range: Range<Int>) -> String {
        images.describedText(in: range, of: characters)
    }

    private func label(
        of formula: FormulaAttachment,
        in language: FormulaAccessibility.Language
    ) -> String {
        let content = formula.content(in: characters)
        let accessibility = try? FormulaAccessibility(
            content: content,
            isDisplay: formula.isDisplay,
            isClosed: formula.isClosed,
            showsSource: formula.showsSource
        )
        return accessibility?.label(in: language) ?? content
    }
}
