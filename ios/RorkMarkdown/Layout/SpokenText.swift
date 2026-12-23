import Foundation

/// A text as VoiceOver reads it, with each formula in words and each image as its alternative text.
struct SpokenText {
    private let characters: NSString

    /// The formulas in the order of the text.
    let formulas: [LaidOutFormula]

    /// The images in the order of the text.
    let images: [LaidOutImage]

    /// The length of the text in UTF-16 code units, where each formula that is typeset counts as
    /// its TeX between two directional isolates.
    var length: Int { characters.length }

    /// Creates the text of a layout.
    init(_ layout: any UnitLayout) {
        characters = layout.text as NSString
        formulas = layout.formulas
        images = layout.images
    }

    /// Creates the text of a table cell that is not laid out.
    ///
    /// - Parameter cell: The text of the cell, where every image is its alternative text.
    init(ofCell cell: BlockText) {
        characters = TableRowLayout.shownText(of: cell.string.string) as NSString
        formulas = cell.formulas.map { formula in
            LaidOutFormula(
                range: formula.range.lowerBound..<formula.range.upperBound,
                opening: formula.delimiters.opening,
                closing: formula.delimiters.closing,
                isDisplay: formula.isDisplay,
                isIsolated: formula.isIsolated,
                isClosed: formula.isClosed,
                showsSource: false
            )
        }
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

    private func describedText(in range: Range<Int>) -> String {
        images.describedText(in: range, of: characters)
    }

    private func label(
        of formula: LaidOutFormula,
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
