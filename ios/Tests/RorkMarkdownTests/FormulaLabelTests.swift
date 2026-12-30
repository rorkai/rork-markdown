import Foundation
@testable import RorkMarkdown
import Testing

private func label(_ tex: String, in language: FormulaAccessibility.Language) throws -> String {
    try FormulaAccessibility(content: tex, isDisplay: false, isClosed: true, showsSource: false)
        .label(in: language)
}

/// Returns the lines of a file in `fixtures/formula-words` below its first one, by their columns.
///
/// The words are the same on every platform, so the tests of each one read these files.
private func rows(in file: String) throws -> [[String]] {
    let fixture = repository.appending(path: "fixtures/formula-words/\(file)")
    return try String(contentsOf: fixture, encoding: .utf8)
        .split(separator: "\n")
        .dropFirst()
        .map { $0.split(separator: "\t").map(String.init) }
}

private let repository = URL(filePath: #filePath)
    .deletingLastPathComponent()
    .deletingLastPathComponent()
    .deletingLastPathComponent()
    .deletingLastPathComponent()

@Test("A formula's label speaks its spoken form in English and Russian")
func labelSpeaksSpokenForm() throws {
    for row in try rows(in: "formulas.tsv") {
        #expect(try label(row[0], in: .english) == row[1])
        #expect(try label(row[0], in: .russian) == row[2])
    }
}

@Test("The names of characters and operators are those that all platforms share")
func namesAreThoseOfTheFixtures() throws {
    let characters = try rows(in: "characters.tsv")
    for row in try characters + rows(in: "styled-characters.tsv") {
        let character = try #require(row[0].first)
        #expect(FormulaAccessibility.Language.english.name(of: character) == row[1])
        #expect(FormulaAccessibility.Language.russian.name(of: character) == row[2])
    }
    #expect(characters.count == FormulaAccessibility.Language.characterNames.count)
    let operators = try rows(in: "operators.tsv")
    for row in operators {
        let names = try #require(FormulaAccessibility.Language.operatorNames[row[0]])
        #expect(names == (row[1], row[2]))
    }
    #expect(operators.count == FormulaAccessibility.Language.operatorNames.count)
}

@Test("Rows read with English ordinals and Russian numbers")
func rowsReadWithOrdinals() throws {
    let tex =
        "\\begin{matrix} " + (1...23).map(String.init).joined(separator: " \\\\ ")
        + " \\end{matrix}"
    let english = try label(tex, in: .english)
    let russian = try label(tex, in: .russian)
    for row in ["1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "23rd"] {
        #expect(english.contains(" \(row) row "))
    }
    #expect(english.hasPrefix("start 23 by 1 matrix 1st row 1st column 1 2nd row"))
    #expect(russian.hasPrefix("матрица 23 на 1 строка 1 столбец 1 1 строка 2"))
}

@Test("Every character that the math crate names has a name in each language")
func everyCharacterHasNames() throws {
    let file = repository.appending(path: "crates/rork-markdown-math/symbols.txt")
    let characters = try String(contentsOf: file, encoding: .utf8)
        .split(separator: "\n")
        .compactMap { line -> Character? in
            let fields = line.split(separator: "\t")
            guard fields.count > 1, fields[1].hasPrefix("U+"),
                let value = UInt32(fields[1].dropFirst(2), radix: 16),
                let scalar = Unicode.Scalar(value)
            else {
                return nil
            }
            return Character(scalar)
        }
    #expect(characters.count > 400)
    for language in FormulaAccessibility.Language.allCases {
        for character in characters {
            #expect(language.name(of: character) != String(character), "\(character)")
        }
    }
}

@Test(
    "The language of the text around a formula decides that of its words",
    arguments: [
        ("Пусть   — квадрат положительного числа.", .russian),
        ("\u{2066}Ответ:\u{2069} ", .russian),
        ("Let   be a positive real number.", .english),
        ("Soit   un nombre réel strictement positif.", .english),
        ("", .english),
    ] as [(String, FormulaAccessibility.Language)]
)
func textDecidesLanguage(_ text: String, _ expected: FormulaAccessibility.Language) {
    #expect(FormulaAccessibility.Language(of: text) == expected)
}
