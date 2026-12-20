import Foundation
@testable import RorkMarkdown
import Testing

/// A formula's TeX and its labels in English and Russian.
private struct LabelExample: CustomTestStringConvertible, Sendable {
    let tex: String
    let english: String
    let russian: String

    var testDescription: String { tex }
}

private func label(_ tex: String, in language: FormulaAccessibility.Language) throws -> String {
    try FormulaAccessibility(content: tex, isDisplay: false, isClosed: true, showsSource: false)
        .label(in: language)
}

private let labelExamples = [
    LabelExample(
        tex: "\\frac{a}{b}",
        english: "start fraction a over b end fraction",
        russian: "дробь числитель а знаменатель бэ конец дроби"
    ),
    LabelExample(
        tex: "x^2 + y_i",
        english: "x superscript 2 baseline plus y subscript i baseline",
        russian: "икс верхний индекс 2 конец индекса плюс игрек нижний индекс и конец индекса"
    ),
    LabelExample(
        tex: "\\sqrt[3]{x} - \\sqrt{y}",
        english: "root index 3 start root x end root minus start root y end root",
        russian: "корень степени 3 из икс конец корня минус квадратный корень из игрек конец корня"
    ),
    LabelExample(
        tex: "\\binom{n}{k}",
        english: "start binomial n choose k end binomial",
        russian: "число сочетаний из эн по ка конец числа сочетаний"
    ),
    LabelExample(
        tex: "\\sum_{i=1}^n \\hat{x}",
        english:
            "sigma summation underscript i equals 1 overscript n endscripts modifying above x with caret",
        russian: "сумма снизу и равно 1 сверху эн конец индексов икс крышка"
    ),
    LabelExample(
        tex: "\\overline{AB}",
        english: "modifying above upper A upper B with bar",
        russian: "количество заглавная а заглавная бэ черта"
    ),
    LabelExample(
        tex: "\\begin{pmatrix} a & b \\end{pmatrix}",
        english:
            "left parenthesis start 1 by 2 matrix 1st row 1st column a 2nd column b end matrix right parenthesis",
        russian:
            "открывающая круглая скобка матрица 1 на 2 строка 1 столбец 1 а столбец 2 бэ конец матрицы закрывающая круглая скобка"
    ),
    LabelExample(
        tex: "\\begin{aligned} a &= b \\end{aligned}",
        english: "start layout 1st row a equals b end layout",
        russian: "таблица строка 1 а равно бэ конец таблицы"
    ),
    LabelExample(
        tex: "\\underrightarrow{x} \\overrightarrow{x} \\underline{\\hat{y}}",
        english:
            "modifying below x with right arrow modifying above x with right arrow modifying below modifying above y with caret with underbar",
        russian:
            "икс стрелка вправо снизу икс стрелка вправо количество игрек крышка подчёркивание снизу"
    ),
    LabelExample(
        tex: "\\not a \\neq b",
        english: "not a not equals b",
        russian: "не а не равно бэ"
    ),
    LabelExample(
        tex: "\\lim_{x \\to 0} \\sin x",
        english: "limit underscript x right arrow 0 endscripts sine x",
        russian: "предел снизу икс стрелка вправо 0 конец индексов синус икс"
    ),
    LabelExample(
        tex: "\\operatorname*{\\mathbb{E}}_x X",
        english: "double struck upper E underscript x endscripts upper X",
        russian: "двойная заглавная е снизу икс конец индексов заглавная икс"
    ),
    LabelExample(
        tex: "\\limsup_n a_n",
        english: "limit sup underscript n endscripts a subscript n baseline",
        russian: "верхний предел снизу эн конец индексов а нижний индекс эн конец индекса"
    ),
    LabelExample(
        tex: "\\mathbb{R} \\mathbf{v} \\mathfrak{g} \\mathcal{L} \\mathbf{\\Gamma}",
        english: "double struck upper R bold v fraktur g script upper L bold upper Gamma",
        russian:
            "двойная заглавная эр жирная вэ фрактурная джи рукописная заглавная эль жирная заглавная гамма"
    ),
    LabelExample(
        tex: "3.14 + \\mathbf{12} + \\mathbb{1}_A",
        english: "3.14 plus bold 12 plus double struck 1 subscript upper A baseline",
        russian: "3.14 плюс жирная 12 плюс двойная 1 нижний индекс заглавная а конец индекса"
    ),
    LabelExample(
        tex: "\\mathbf{1}\\mathbb{2} + \\mathbf{.5}",
        english: "bold 1 double struck 2 plus bold .5",
        russian: "жирная 1 двойная 2 плюс жирная .5"
    ),
    LabelExample(
        tex: "x\u{20D2} = y",
        english: "x\u{20D2} equals y",
        russian: "икс\u{20D2} равно игрек"
    ),
    LabelExample(
        tex: "\\text{if } x \\operatorname{rank} A \\text{ is not\\textbf{able}}",
        english: "if x rank upper A is notable",
        russian: "if икс rank заглавная а is notable"
    ),
    LabelExample(
        tex: "f'(x) \\perp y",
        english: "f prime left parenthesis x right parenthesis perpendicular to y",
        russian:
            "эф штрих открывающая круглая скобка икс закрывающая круглая скобка перпендикулярно игрек"
    ),
    LabelExample(
        tex: "x \\in ж",
        english: "x element of ж",
        russian: "икс принадлежит ж"
    ),
]

@Test("A formula's label speaks its spoken form in English and Russian", arguments: labelExamples)
private func labelSpeaksSpokenForm(_ example: LabelExample) throws {
    #expect(try label(example.tex, in: .english) == example.english)
    #expect(try label(example.tex, in: .russian) == example.russian)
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
    let file = URL(filePath: #filePath)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appending(path: "crates/rork-markdown-math/symbols.txt")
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
    "A character reads by its own scalars",
    arguments: [
        ("\u{3A9}", "upper Omega", "заглавная омега"),
        ("\u{2126}", "ohm", "ом"),
        ("K", "upper K", "заглавная ка"),
        ("\u{212A}", "kelvin", "кельвин"),
        ("\u{307}", "dot", "точка"),
        ("\u{20D7}", "right arrow", "стрелка вправо сверху"),
        ("·", "dot", "умножить"),
        ("\u{1D6FB}", "italic nabla", "курсивная набла"),
        ("\u{1D482}", "bold italic a", "жирная а"),
        ("\u{1D7CA}", "bold upper Digamma", "жирная заглавная дигамма"),
        ("\u{2F42}", "\u{2F42}", "\u{2F42}"),
        ("\u{1F12B}", "\u{1F12B}", "\u{1F12B}"),
    ] as [(Character, String, String)]
)
func characterReadsByScalars(_ character: Character, _ english: String, _ russian: String) {
    #expect(FormulaAccessibility.Language.english.name(of: character) == english)
    #expect(FormulaAccessibility.Language.russian.name(of: character) == russian)
}

/// Returns a paragraph's rendered text and its formulas from parts that alternate between prose
/// and the content of an inline formula.
private func paragraph(_ parts: [String]) -> (String, [CoreFontState.Formula]) {
    var text = ""
    var formulas: [CoreFontState.Formula] = []
    for (index, part) in parts.enumerated() {
        guard !index.isMultiple(of: 2) else {
            text += part
            continue
        }
        let start = text.utf8.count
        text += "\u{2066}\(part)\u{2069}"
        formulas.append(
            CoreFontState.Formula(
                range: start..<text.utf8.count,
                identity: UInt32(start),
                isClosed: true,
                isDisplay: false
            )
        )
    }
    return (text, formulas)
}

@Test(
    "A paragraph's language decides the language of its formulas",
    arguments: [
        (["Пусть ", "x^2", " — квадрат положительного числа."], .russian),
        (["Ответ: ", "\\frac{\\sqrt{x^2 + y^2}}{\\sin \\theta \\cos \\theta}"], .russian),
        (["\u{2066}Ответ:\u{2069} ", "x"], .russian),
        (["Ответ: ", "\\text{\u{2069} if and only if it is unique}"], .russian),
        (["Let ", "x", " be a positive real number."], .english),
        (["Soit ", "x", " un nombre réel strictement positif."], .english),
        (["", "\\frac{f(x+h) - f(x)}{h}"], .english),
        ([""], .english),
    ] as [([String], FormulaAccessibility.Language)]
)
func paragraphDecidesLanguage(_ parts: [String], _ expected: FormulaAccessibility.Language) {
    let (text, formulas) = paragraph(parts)
    #expect(FormulaAccessibility.Language(of: text, formulas: formulas) == expected)
}
