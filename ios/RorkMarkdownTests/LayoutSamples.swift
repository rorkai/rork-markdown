import Foundation
import RorkMarkdown
import Testing
import UIKit

/// A text size that the layout tests run at.
enum TextSize: String, CaseIterable, Sendable {
    case smallest
    case standard
    case largest

    var category: UIContentSizeCategory {
        switch self {
        case .smallest: .extraSmall
        case .standard: .large
        case .largest: .accessibilityExtraExtraExtraLarge
        }
    }

    var traits: UITraitCollection {
        UITraitCollection.traits(.light, category)
    }

    var style: LayoutStyle {
        LayoutStyle.standard(for: traits)
    }
}

extension LayoutStyle {
    /// How far in points a list moves its text by default, as an item with a bullet shows it.
    var listIndent: CGFloat {
        let list = TestBlock.list(TestList(items: [(nil, [.paragraph([.text("a")])])]))
        let document = TestDocument([list])
        let text = BlockText(
            block: document.blocks[0],
            source: SourceSpan(document.source),
            style: self,
            width: 1_000
        ).string
        let paragraph = text.attribute(.paragraphStyle, at: 0, effectiveRange: nil)
        return (paragraph as? NSParagraphStyle)?.headIndent ?? .nan
    }
}

/// A document that the layout tests lay out, with a name for the test report.
struct LayoutSample: Sendable, CustomTestStringConvertible {
    let name: String
    let document: TestDocument

    var testDescription: String { name }

    /// The width in points that the tests lay samples out at.
    static let width: CGFloat = 340

    /// Lays out every block of the sample.
    func layouts(style: LayoutStyle) throws -> [CoreBlockLayout] {
        let fonts = try #require(CoreFontState.shared)
        return try document.blocks.map { block in
            try CoreBlockLayout(
                block: block,
                source: SourceSpan(document.source),
                style: style,
                width: Self.width,
                fonts: fonts
            )
        }
    }
}

/// The documents that the layout tests run on.
///
/// One sample covers each block type, one covers quotation marks in Chinese text and one covers
/// scripts that are written without spaces between words. The text-correctness corpus runs in a
/// paragraph, a heading, a list item followed by another item, and a quote.
enum LayoutSamples {
    static let directory = URL(filePath: #filePath)
        .deletingLastPathComponent()
        .appending(path: "Fixtures", directoryHint: .isDirectory)

    private struct CorpusEntry: Decodable {
        let name: String
        let text: String
    }

    /// Returns the corpus entries by name, in the order of the fixture file.
    ///
    /// - Throws: An error when the fixture cannot be read or holds no entry, so that a test over
    ///   the corpus cannot pass by running nothing.
    static func corpus() throws -> [(name: String, text: String)] {
        let data = try Data(contentsOf: directory.appending(path: "TextCorrectness.json"))
        let entries = try JSONDecoder().decode([CorpusEntry].self, from: data)
        guard !entries.isEmpty else {
            throw PatchFixtureError(description: "TextCorrectness.json holds no entry.")
        }
        return entries.map { ($0.name, $0.text) }
    }

    /// Returns the samples for each block type, for quotation marks and for words without spaces,
    /// then the corpus in each block context.
    static func all() throws -> [LayoutSample] {
        let corpus = try corpus().flatMap { name, text in
            [
                LayoutSample(name: "\(name) paragraph", document: .paragraph(text)),
                LayoutSample(
                    name: "\(name) heading",
                    document: TestDocument([.heading(2, [.text(text)])])
                ),
                LayoutSample(
                    name: "\(name) list item before another",
                    document: TestDocument([
                        .list(
                            TestList(
                                isOrdered: true,
                                items: [
                                    (nil, [.paragraph([.text(text)])]),
                                    (nil, [.paragraph([.text(latin)])]),
                                ]
                            )
                        )
                    ])
                ),
                LayoutSample(
                    name: "\(name) quote",
                    document: TestDocument([.quote([.paragraph([.text(text)])])])
                ),
            ]
        }
        return blockTypes + [chineseQuotationMarks, wordsWithoutSpaces] + corpus
    }

    static let latin =
        "Pack the umbrella, the map and a sandwich, because the train north along the coast "
        + "takes most of the morning and the café in the station opens late."

    /// A paragraph that quotes Chinese words and one that quotes Latin words.
    static let chineseQuotationMarks = LayoutSample(
        name: "chinese quotation marks",
        document: TestDocument([
            .paragraph([
                .text("先打开“安装模式”，再把支架固定在“离地一米”的位置，然后点“开始”按钮，等屏幕显示‘已连接’三个字。")
            ]),
            .paragraph([
                .text("在“Station”应用里打开“Settings”页面，再点“Sync”按钮，就能看到“Rain”和“Snow”两张卡片。")
            ]),
        ])
    )

    /// Paragraphs of Thai, Lao, Khmer and Burmese, some of which quote words or mix in Latin
    /// letters and digits.
    static let wordsWithoutSpaces = LayoutSample(
        name: "words without spaces",
        document: TestDocument([
            .paragraph([
                .text(
                    "เปิดแอป Settings แล้วแตะ“การเชื่อมต่อ”เพื่อเปิดWi-Fiหรือ5Gในเครื่องของคุณ จากนั้นเลือกเครือข่ายแล้วพิมพ์รหัสผ่านให้ครบ"
                )
            ]),
            .paragraph([
                .text("ການເດີນທາງໄປສະຖານີລົດໄຟໃຊ້ເວລາປະມານສິບຫ້ານາທີຈາກໂຮງແຮມແຄມແມ່ນ້ຳ ແລະທ່ານຄວນຊື້ປີ້ລ່ວງໜ້າ")
            ]),
            .paragraph([
                .text("ការធ្វើដំណើរទៅស្ថានីយ៍រថភ្លើងចំណាយពេលប្រហែលដប់ប្រាំនាទី ហើយប៉ះ“ការតភ្ជាប់”ដើម្បីបើកWi-Fi។")
            ]),
            .paragraph([
                .text("ဤအကြောင်းအရာကိုနားလည်လွယ်အောင်ရှင်းပြပေးတဲ့အတွက်ကျေးဇူးအများကြီးတင်ပါတယ်။ Settings ကိုဖွင့်ပြီး OK နှိပ်ပါ။")
            ]),
        ])
    )

    static let blockTypes: [LayoutSample] = [
        LayoutSample(
            name: "headings",
            document: TestDocument(
                (1...6).map { level in .heading(level, [.text("Level \(level) heading " + latin)]) }
            )
        ),
        LayoutSample(
            name: "inline styles",
            document: TestDocument([
                .paragraph([
                    .text("Plain, "), .emphasis([.text("emphasis")]), .text(", "),
                    .strong([.text("strong")]), .text(", "),
                    .strong([.emphasis([.text("both")])]), .text(", "),
                    .strikethrough([.text("struck")]), .text(", "), .code("code span"),
                    .text(" and "), .link("https://example.com", [.text("a link to Acme")]),
                    .text(", then a hard break"), .lineBreak, .text("and a soft break\nafter it."),
                ])
            ])
        ),
        LayoutSample(
            name: "nested bullet list",
            document: TestDocument([
                .list(
                    TestList(items: [
                        (nil, [.paragraph([.text("First item. " + latin)])]),
                        (
                            nil,
                            [
                                .paragraph([.text("Second item")]),
                                .list(
                                    TestList(items: [
                                        (nil, [.paragraph([.text("Nested item. " + latin)])]),
                                        (
                                            nil,
                                            [
                                                .paragraph([.text("Nested again")]),
                                                .list(
                                                    TestList(items: [
                                                        (nil, [.paragraph([.text(latin)])])
                                                    ])
                                                ),
                                            ]
                                        ),
                                    ])
                                ),
                            ]
                        ),
                    ])
                )
            ])
        ),
        LayoutSample(
            name: "ordered loose list",
            document: TestDocument([
                .list(
                    TestList(
                        isOrdered: true,
                        isLoose: true,
                        start: 9,
                        items: [
                            (nil, [.paragraph([.text("Ninth. " + latin)])]),
                            (
                                nil,
                                [
                                    .paragraph([.text("Tenth, with two paragraphs.")]),
                                    .paragraph([.text(latin)]),
                                ]
                            ),
                            (nil, [.paragraph([.text("Eleventh.")])]),
                        ]
                    )
                )
            ])
        ),
        LayoutSample(
            name: "task list",
            document: TestDocument([
                .list(
                    TestList(items: [
                        (true, [.paragraph([.text("Done task. " + latin)])]),
                        (false, [.paragraph([.text("Open task")])]),
                        (false, []),
                    ])
                )
            ])
        ),
        LayoutSample(
            name: "quote",
            document: TestDocument([
                .quote([
                    .paragraph([.text("Quoted. " + latin)]),
                    .quote([.paragraph([.text("Nested quote. " + latin)])]),
                    .list(TestList(items: [(nil, [.paragraph([.text("A list in a quote")])])])),
                ])
            ])
        ),
        LayoutSample(
            name: "code block",
            document: TestDocument([
                .code(
                    info: "swift",
                    lines: [
                        "let greeting = \"Hello\"",
                        "",
                        "func longLine() { print(\"" + latin + "\") }",
                    ]
                )
            ])
        ),
        LayoutSample(
            name: "code line with marks below",
            document: TestDocument([
                .code(
                    info: "",
                    lines: [
                        "u\u{323}\u{324}\u{325}\u{326}\u{327}\u{328}\u{329}\u{32A} = p\u{323}\u{323}\u{323}",
                        "let next = 1",
                    ]
                )
            ])
        ),
        LayoutSample(
            name: "several blocks",
            document: TestDocument([
                .heading(2, [.text("A heading")]),
                .paragraph([.text(latin)]),
                .list(TestList(items: [(nil, [.paragraph([.text(latin)])])])),
            ])
        ),
    ]
}
