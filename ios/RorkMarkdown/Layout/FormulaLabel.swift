import Foundation
import NaturalLanguage

extension FormulaAccessibility {
    /// A language whose words a formula's label can use.
    ///
    /// The raw value is the language's BCP 47 code. A formula's accessibility element takes it as
    /// its `accessibilityLanguage`, so VoiceOver speaks the label with a voice for its words.
    package enum Language: String, CaseIterable, Sendable {
        /// English, in the words of MathSpeak as Speech Rule Engine 4.1.6 speaks it.
        case english = "en"

        /// Russian, in words from the Russian rules of MathCAT 0.7.7.
        case russian = "ru"

        /// Tells the language of the paragraph that holds a formula.
        ///
        /// The content of each inline formula, from U+2066 to the next U+2069, takes no part, so
        /// TeX does not read as English. A paragraph in a language without words here, or in a
        /// language that cannot be told, gives English.
        ///
        /// - Parameter text: The paragraph's rendered text.
        package init(of text: String) {
            var prose = String.UnicodeScalarView()
            var isInFormula = false
            for scalar in text.unicodeScalars {
                switch scalar {
                case "\u{2066}":
                    isInFormula = true
                case "\u{2069}" where isInFormula:
                    isInFormula = false
                    prose.append(" ")
                case _ where !isInFormula:
                    prose.append(scalar)
                default:
                    break
                }
            }
            let language = NLLanguageRecognizer.dominantLanguage(for: String(prose))
            self = language.flatMap { Self(rawValue: $0.rawValue) } ?? .english
        }
    }

    /// The formula's spoken form in the words of a language, which its accessibility element
    /// takes as its label.
    package func label(in language: Language) -> String {
        language.words(for: spokenForm)
    }
}

extension FormulaAccessibility.Language {
    /// Speaks the tokens of a spoken form in this language.
    ///
    /// Each token has words of its own, with two exceptions in Russian, which follow MathCAT. An
    /// accent follows its base, as in "икс крышка", and a root with an index reads as "корень
    /// степени 3 из икс". A root that starts while the index of another is open reads as that
    /// root's.
    fileprivate func words(for tokens: [FormulaAccessibility.SpokenToken]) -> String {
        let isEnglish = self == .english
        let ordinals = NumberFormatter()
        ordinals.locale = Locale(identifier: "en")
        ordinals.numberStyle = .ordinal
        let ordinal = { (number: Int) in ordinals.string(from: number as NSNumber) ?? "\(number)" }
        var words: [String] = []
        var openIndexes = 0
        for (position, token) in tokens.enumerated() {
            switch token {
            case .symbol(let character):
                words.append(name(of: character))
            case .number(let digits):
                words.append(digits.decomposedStringWithCompatibilityMapping)
            case .name(let name):
                words.append(operatorName(name))
            case .text(let text):
                words.append(text.trimmingCharacters(in: .whitespacesAndNewlines))
            case .not:
                words.append(isEnglish ? "not" : "не")
            case .startFraction:
                words.append(isEnglish ? "start fraction" : "дробь числитель")
            case .over:
                words.append(isEnglish ? "over" : "знаменатель")
            case .endFraction:
                words.append(isEnglish ? "end fraction" : "конец дроби")
            case .startBinomial:
                words.append(isEnglish ? "start binomial" : "число сочетаний из")
            case .choose:
                words.append(isEnglish ? "choose" : "по")
            case .endBinomial:
                words.append(isEnglish ? "end binomial" : "конец числа сочетаний")
            case .rootIndex:
                openIndexes += 1
                words.append(isEnglish ? "root index" : "корень степени")
            case .startRoot where openIndexes > 0:
                openIndexes -= 1
                words.append(isEnglish ? "start root" : "из")
            case .startRoot:
                words.append(isEnglish ? "start root" : "квадратный корень из")
            case .endRoot:
                words.append(isEnglish ? "end root" : "конец корня")
            case .superscript:
                words.append(isEnglish ? "superscript" : "верхний индекс")
            case .subscript:
                words.append(isEnglish ? "subscript" : "нижний индекс")
            case .baseline:
                words.append(isEnglish ? "baseline" : "конец индекса")
            case .underscript:
                words.append(isEnglish ? "underscript" : "снизу")
            case .overscript:
                words.append(isEnglish ? "overscript" : "сверху")
            case .endscripts:
                words.append(isEnglish ? "endscripts" : "конец индексов")
            case .modifyingAbove:
                words.append(isEnglish ? "modifying above" : quantity(before: position, in: tokens))
            case .modifyingBelow:
                words.append(isEnglish ? "modifying below" : quantity(before: position, in: tokens))
            case .with:
                words.append(isEnglish ? "with" : "")
            case .startMatrix(let rows, let columns):
                words.append(
                    isEnglish
                        ? "start \(rows) by \(columns) matrix" : "матрица \(rows) на \(columns)"
                )
            case .endMatrix:
                words.append(isEnglish ? "end matrix" : "конец матрицы")
            case .startLayout:
                words.append(isEnglish ? "start layout" : "")
            case .endLayout:
                words.append(isEnglish ? "end layout" : "")
            case .row(let row):
                words.append(isEnglish ? "\(ordinal(row)) row" : "строка \(row)")
            case .column(let column):
                words.append(isEnglish ? "\(ordinal(column)) column" : "столбец \(column)")
            }
        }
        return words.filter { !$0.isEmpty }.joined(separator: " ")
    }

    /// Returns the name of a character, such as "plus" for `+`.
    ///
    /// A styled letter, digit or Greek letter that the tables leave out, such as `𝐯` or `ℝ`, reads
    /// as the words for its style before the name of its plain character, so `ℝ` reads as "double
    /// struck upper R". A character without a name reads as itself, which VoiceOver names in the
    /// element's language.
    func name(of character: Character) -> String {
        if let names = Self.characterNames[character] {
            return self == .english ? names.english : names.russian
        }
        return styledName(of: character) ?? String(character)
    }

    /// Returns the name of a styled character from the words for its style in its Unicode name
    /// and the name of the plain character that its compatibility decomposition gives.
    private func styledName(of character: Character) -> String? {
        guard character.unicodeScalars.count == 1,
            let unicodeName = character.unicodeScalars.first?.properties.name
        else {
            return nil
        }
        let plain = String(character).decomposedStringWithCompatibilityMapping
        let styles = unicodeName.split(separator: " ").compactMap(style(named:))
        guard plain.count == 1, let base = plain.first, base != character,
            !styles.isEmpty || unicodeName.hasPrefix("MATHEMATICAL ")
        else {
            return nil
        }
        let spoken = styles == [style(named: "ITALIC")] ? [] : styles.filter { !$0.isEmpty }
        return (spoken + [name(of: base)]).joined(separator: " ")
    }

    /// Returns the words for a style that a word of a Unicode name gives, which are empty for a
    /// style that Russian leaves unsaid, or `nil` for a word that names no style.
    ///
    /// An italic letter alone reads without "italic", because math letters are italic already.
    private func style(named word: Substring) -> String? {
        let isEnglish = self == .english
        return switch word {
        case "BOLD": isEnglish ? "bold" : "жирная"
        case "ITALIC": isEnglish ? "italic" : ""
        case "SCRIPT": isEnglish ? "script" : "рукописная"
        case "FRAKTUR", "BLACK-LETTER": isEnglish ? "fraktur" : "фрактурная"
        case "DOUBLE-STRUCK": isEnglish ? "double struck" : "двойная"
        case "SANS-SERIF": isEnglish ? "sans serif" : ""
        case "MONOSPACE": isEnglish ? "monospace" : ""
        default: nil
        }
    }

    /// Returns the name of an operator name such as `sin`, or the name as written when it is
    /// not one that TeX defines.
    private func operatorName(_ name: String) -> String {
        if let names = Self.operatorNames[name] {
            return self == .english ? names.english : names.russian
        }
        return name.replacing("\u{2009}", with: " ")
    }

    /// Returns "количество", MathCAT's word for a base of more than one token, when the base of
    /// the accent that starts at `position` has more than one, or nothing otherwise.
    private func quantity(
        before position: Int,
        in tokens: [FormulaAccessibility.SpokenToken]
    ) -> String {
        var depth = 0
        var count = 0
        for token in tokens[(position + 1)...] {
            switch token {
            case .modifyingAbove, .modifyingBelow:
                depth += 1
            case .with where depth == 0:
                return count > 1 ? "количество" : ""
            case .with:
                depth -= 1
            default:
                break
            }
            count += 1
        }
        return count > 1 ? "количество" : ""
    }
}
