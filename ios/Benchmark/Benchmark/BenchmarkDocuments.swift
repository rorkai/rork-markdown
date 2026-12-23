/// Synthetic documents with the size and shape of long replies.
///
/// The text is written for the benchmark. Every document is the same on every run.
enum BenchmarkDocuments {
    private static let sentences = [
        "The scheduler keeps a queue of tasks and runs the oldest one first.",
        "Each worker reports its progress after every batch, so the dashboard stays current.",
        "When a request fails, the client waits and tries again with the same token.",
        "Caching the parsed configuration saves about a third of the start-up time.",
        "The report lists every file that changed, grouped by the folder that holds it.",
        "A smaller buffer lowers memory use but costs one extra read for large inputs.",
        "The importer skips rows without an id and counts them in the summary.",
    ]

    private static let japanese = [
        "このライブラリは、長い返信でも一定の速さで文字を表示できるように設計されています。",
        "表の各行は個別に配置されるため、新しい行が届いても前の行は再計算されません。",
        "日本語の文章は、行の折り返しが単語の区切りではなく文字の単位で行われます。",
    ]

    private static let burmese = [
        "မြန်မာဘာသာစကားသည် အပေါ်နှင့်အောက်သို့ ရောက်သော အက္ခရာများ ပါဝင်သည်။",
        "စာကြောင်းတစ်ကြောင်းစီသည် နောက်စာကြောင်းနှင့် မထိစေရန် နေရာလုံလောက်စွာ ရှိရမည်။",
    ]

    /// A reply of about `length` UTF-16 code units, made of repeating sections with headings,
    /// paragraphs, lists, code, quotes, tables and Japanese and Burmese text.
    static func longReply(length: Int = 318_000) -> TestDocument {
        var blocks: [TestBlock] = []
        var size = 0
        var section = 0
        while size < length {
            let part = sectionBlocks(section)
            size += TestDocument(part).source.count + 2 * part.count
            blocks += part
            section += 1
        }
        return TestDocument(blocks)
    }

    /// A reply that is one paragraph of about `length` UTF-16 code units, made of sentences with
    /// bold, italic and inline code and links.
    static func longParagraph(length: Int = 325_000) -> TestDocument {
        var inlines: [TestInline] = []
        var size = 0
        var seed = 0
        while size < length {
            let part = Self.inlines(seed) + [.text(" ")]
            size += TestDocument([.paragraph(part)]).source.count
            inlines += part
            seed += 1
        }
        return TestDocument([.paragraph(inlines)])
    }

    /// The number of sections in ``markers(longSection:sections:)``.
    static let markerSections = 120

    /// The number of blocks in each section of ``markers(longSection:sections:)``.
    static let markerSectionBlocks = 5

    /// Returns a reply of marked sections that a screen recording checks frame by frame.
    ///
    /// Each section starts with a paragraph that names it, such as "Section 3.", and holds a red
    /// square emoji inside a left-to-right isolate, which keeps it in tiles, right above a block in
    /// the link color, which strips draw. If tiles and strips show different layouts in a frame,
    /// the two marks move apart, or one shows without the other. A code block follows with a green
    /// square emoji as its code, so a recording also shows whether the code card and its code move
    /// with the text. The reply opens with a row of blocks in the text color above a code block, so
    /// a recording also shows whether the strips and the code card switch to dark mode together.
    ///
    /// - Parameters:
    ///   - longSection: The section whose first paragraph holds three sentences instead of one,
    ///     or `nil` for none.
    ///   - sections: The number of sections.
    /// - Returns: The reply. The first paragraph of section `k` is block `4 + 5k`.
    static func markers(longSection: Int? = nil, sections: Int = markerSections) -> TestDocument {
        var blocks: [TestBlock] = [
            .paragraph([.text(String(repeating: "\u{2588}", count: 12))]),
            .code(info: "swift", lines: ["let x = 1"]),
            .paragraph([.text(sentence(0))]),
        ]
        for section in 0..<sections {
            let sentences = (0..<(section == longSection ? 3 : 1)).map { sentence(section + $0) }
            blocks += [
                .paragraph([.text("Section \(section). " + sentences.joined(separator: " "))]),
                .paragraph([.text("\u{2066}\u{1F7E5}\u{2069}")]),
                .paragraph([.link("https://example.com/\(section)", [.text("\u{2588}")])]),
                .code(info: "swift", lines: ["\u{1F7E9}"]),
                .paragraph([.text(sentence(section + 3))]),
            ]
        }
        return TestDocument(blocks)
    }

    /// The Markdown source of a reply with 150 formulas, 135 of them in its text.
    ///
    /// Its formulas, list items and paragraphs are about as many and as long as those of the
    /// Claude attempt with the most formulas in s1K, one of the datasets of `docs/Math.md`.
    static func mathReply() -> String {
        String(decoding: resource("math-reply", extension: "txt"), as: UTF8.self)
    }

    /// The Markdown source of eight replies with 150 formulas each.
    ///
    /// Each is the text of ``mathReply()`` with the letters of its formulas moved along the
    /// alphabet by another distance, because the replies of a chat rarely repeat a formula and the
    /// library lays out a repeated one only once.
    static func mathChat() -> [String] {
        let reply = Array(mathReply().utf8)
        let distances: Range<UInt8> = 0..<8
        return distances.map { distance in
            var shifted = reply
            var isInFormula = false
            for (index, byte) in reply.enumerated() {
                if byte == UInt8(ascii: "$") {
                    if reply[index - 1] != byte {
                        isInFormula.toggle()
                    }
                } else if isInFormula, isLetter(byte), !isLetter(reply[index - 1]),
                    reply[index - 1] != UInt8(ascii: "\\"), !isLetter(reply[index + 1])
                {
                    let first = byte < UInt8(ascii: "a") ? UInt8(ascii: "A") : UInt8(ascii: "a")
                    shifted[index] = first + (byte - first + distance) % 26
                }
            }
            return String(decoding: shifted, as: UTF8.self)
        }
    }

    private static func isLetter(_ byte: UInt8) -> Bool {
        (UInt8(ascii: "a")...UInt8(ascii: "z")).contains(byte | 0x20)
    }

    /// The Markdown source of the `math` document in `fixtures/documents`.
    static func mathDocument() -> String {
        String(
            decoding: resource("math", extension: "md", subdirectory: "documents"),
            as: UTF8.self
        )
    }

    /// The Markdown source of a paragraph with 50 formulas in its text, followed by an alignment
    /// with as many rows as fit into a formula.
    static func mathAtLimits() -> String {
        let sentences = (1...50).map {
            "Step \($0) takes $t_{\($0)} = \\frac{\($0)}{\($0 + 1)}$ of the time."
        }
        var alignment = "\n\\begin{aligned}\n"
        let end = "\\end{aligned}\n"
        var row = 1
        while true {
            let next =
                "S_{\(row)} &= \\sum_{i=1}^{\(row)} i = "
                + "\\frac{\(row)(\(row) + 1)}{2} = \(row * (row + 1) / 2) \\\\\n"
            guard alignment.utf16.count + next.utf16.count + end.utf16.count <= longestFormula
            else {
                break
            }
            alignment += next
            row += 1
        }
        return sentences.joined(separator: " ") + "\n\n$$" + alignment + end + "$$\n"
    }

    /// The length in UTF-16 code units of the longest formula that typesets.
    private static let longestFormula = 8_192

    /// The Markdown source of release notes of about `length` UTF-8 bytes.
    ///
    /// Each section has a heading and a paragraph with struck text and bare links. A table of 12
    /// rows with code and strong text in its cells follows, then a task list of 8 items.
    static func releaseNotes(length: Int = 349_000) -> String {
        var text = ""
        var section = 0
        while text.utf8.count < length {
            text += "## Release \(section)\n\n"
            text += "See www.example.com/releases/\(section) and "
            text += "https://example.com/notes?id=\(section)&tab=changes for details, or write to "
            text += "team\(section)@example.com. ~~The old page~~ moved to www.example.org.\n\n"
            text += "| Package | Version | Status | Owner | Notes |\n"
            text += "| :--- | :---: | ---: | --- | --- |\n"
            for row in 0..<12 {
                text += "| `pkg-\(row)` | 1.\(section).\(row) | **ok** | dev \(row) | "
                text += "https://example.com/p/\(row) |\n"
            }
            text += "\n"
            for item in 0..<8 {
                let mark = item.isMultiple(of: 3) ? "x" : " "
                text +=
                    "- [\(mark)] Task \(item) of release \(section), www.example.org/t/\(item)\n"
            }
            text += "\n"
            section += 1
        }
        return text
    }

    /// A reply that holds one code block of `lines` lines.
    static func codeReply(lines: Int = 400) -> TestDocument {
        TestDocument([
            .paragraph([.text("Here is the whole module:")]),
            .code(info: "swift", lines: (0..<lines).map(codeLine)),
        ])
    }

    /// A reply that is one code block of about `length` UTF-16 code units.
    static func longCodeReply(length: Int = 1_048_576) -> TestDocument {
        var lines: [String] = []
        var size = 0
        while size < length {
            let line = codeLine(lines.count)
            size += line.utf16.count + 1
            lines.append(line)
        }
        return TestDocument([.code(info: "swift", lines: lines)])
    }

    /// A reply that is one HTML table of about `length` UTF-16 code units.
    static func longHTMLReply(length: Int = 65_536) -> TestDocument {
        var lines = ["<table>"]
        var size = 0
        while size < length {
            let line = "<tr><td>\(lines.count)</td><td>\(sentence(lines.count))</td></tr>"
            size += line.utf16.count + 1
            lines.append(line)
        }
        return TestDocument([.html(lines: lines + ["</table>"])])
    }

    /// A reply of Japanese and Burmese paragraphs.
    static func scriptsReply() -> TestDocument {
        TestDocument(
            (0..<40).map { index in
                let source = index.isMultiple(of: 2) ? japanese : burmese
                return .paragraph(
                    [
                        .text(
                            (0..<3).map { source[(index + $0) % source.count] }.joined(
                                separator: " "
                            )
                        )
                    ]
                )
            }
        )
    }

    /// A reply that holds a table of 50 rows and 8 columns.
    static func tableReply() -> TestDocument {
        TestDocument([
            .paragraph([.text("The measurements for each run:")]),
            .table(table(rows: 50, columns: 8)),
        ])
    }

    /// A reply that holds a table of 1,000 rows, whose last column holds sentences.
    static func longTableReply(columns: Int) -> TestDocument {
        let rows = table(rows: 1_000, columns: columns - 1).enumerated().map { index, cells in
            cells + [[.text(index == 0 ? "Notes" : sentence(index))]]
        }
        return TestDocument([
            .paragraph([.text("The measurements for each run:")]),
            .table(rows),
        ])
    }

    /// A conversation of short questions and replies of every kind, one document per message.
    static func transcript(messages: Int = 200) -> [TestDocument] {
        (0..<messages).map { index in
            guard !index.isMultiple(of: 2) else {
                return TestDocument([.paragraph([.text(sentence(index) + " What changed?")])])
            }
            switch (index / 2) % 6 {
            case 0:
                return TestDocument((0..<4).map { .paragraph(inlines($0 + index)) })
            case 1:
                return TestDocument([.paragraph(inlines(index)), list(items: 8, seed: index)])
            case 2:
                return TestDocument([
                    .paragraph(inlines(index)),
                    .code(info: "swift", lines: (0..<30).map { codeLine($0 + index) }),
                ])
            case 3:
                return TestDocument([
                    .paragraph(inlines(index)), .table(table(rows: 10, columns: 4)),
                ])
            case 4:
                return TestDocument([
                    .paragraph([.text(japanese[index % japanese.count])]),
                    .paragraph([.text(burmese[index % burmese.count])]),
                ])
            default:
                return TestDocument(sectionBlocks(index) + sectionBlocks(index + 1))
            }
        }
    }

    /// Returns the conversation of ``transcript(messages:)`` with every 16th reply replaced by a
    /// list of six Japanese paragraphs of 1,000 to 2,000 characters.
    ///
    /// Each paragraph is one layout unit, short enough for the main thread to lay out.
    static func scrollUpTranscript() -> [TestDocument] {
        transcript().enumerated().map { index, document in
            guard index % 32 == 31 else {
                return document
            }
            return TestDocument([
                .list(
                    TestList(
                        items: (0..<6).map { item in
                            let length = 1_000 + 250 * ((index + item) % 5)
                            return (nil, [.paragraph([.text(japaneseText(length: length))])])
                        }
                    )
                )
            ])
        }
    }

    /// Returns Japanese text of a number of characters, made of the Japanese sentences in turn.
    private static func japaneseText(length: Int) -> String {
        var text = ""
        var sentence = 0
        while text.count < length {
            text += japanese[sentence % japanese.count]
            sentence += 1
        }
        return String(text.prefix(length))
    }

    /// A conversation whose replies each hold two code cards with lines wider than the screen,
    /// between paragraphs.
    ///
    /// The first line of each card is a row of blocks, so that a screen recording can follow the
    /// code as it scrolls sideways.
    ///
    /// - Parameters:
    ///   - messages: The number of messages, every other one a reply.
    ///   - lines: The number of lines in each card.
    /// - Returns: The messages of the conversation, in order.
    static func cardTranscript(messages: Int = 60, lines: Int = 12) -> [TestDocument] {
        func code(_ seed: Int) -> [String] {
            (0..<lines).map { line in
                guard line > 0 else {
                    return String(
                        repeating: "\u{2588}\u{2588}" + String(repeating: " ", count: 30),
                        count: 8
                    )
                }
                let note = String(
                    repeating: "step \(line + seed) keeps the total within the budget ",
                    count: 1 + (line + seed) % 2
                )
                return codeLine(line + seed) + " // " + note
            }
        }
        return (0..<messages).map { index in
            guard !index.isMultiple(of: 2) else {
                return TestDocument([.paragraph([.text(sentence(index) + " Show the code?")])])
            }
            return TestDocument([
                .paragraph(inlines(index)),
                .code(info: "swift", lines: code(index)),
                .paragraph(inlines(index + 1)),
                .code(info: "swift", lines: code(index + 7)),
            ])
        }
    }

    /// Returns a conversation whose replies each show ten photos with a paragraph above each.
    static func imageTranscript(messages: Int = 12) -> [TestDocument] {
        (0..<messages).map { index in
            guard !index.isMultiple(of: 2) else {
                return TestDocument([.paragraph([.text(sentence(index) + " Show the photos?")])])
            }
            return TestDocument(
                BenchmarkImageRenderer.addresses.enumerated().flatMap { photo, address in
                    [
                        TestBlock.paragraph(inlines(index + photo)),
                        .paragraph([.image(address, "Photo \(photo + 1)")]),
                    ]
                }
            )
        }
    }

    /// Returns the first 40 messages of ``transcript(messages:)`` with a long reply of six parts
    /// after the 14th and the 28th.
    static func reversalTranscript() -> [TestDocument] {
        var documents = transcript(messages: 40)
        for (position, seed) in [(28, 40), (14, 20)] {
            documents.insert(
                TestDocument((0..<6).flatMap { sectionBlocks(seed + $0 * 2) }),
                at: position
            )
        }
        return documents
    }

    private static func sectionBlocks(_ section: Int) -> [TestBlock] {
        var blocks: [TestBlock] = [
            .heading(2, [.text("Part \(section + 1)")]),
            .paragraph(inlines(section)),
            .paragraph(inlines(section + 3)),
            list(items: 8, seed: section),
            .code(info: "swift", lines: (0..<24).map { codeLine(section * 24 + $0) }),
            .quote([.paragraph([.text(sentence(section + 5))])]),
            .paragraph([.text(japanese[section % japanese.count] + japanese[(section + 1) % 3])]),
            .paragraph([.text(burmese[section % burmese.count])]),
            .list(
                TestList(
                    isOrdered: true,
                    items: (0..<5).map { (nil, [.paragraph([.text(sentence(section + $0))])]) }
                )
            ),
        ]
        if section.isMultiple(of: 3) {
            blocks.insert(.table(table(rows: 8, columns: 4)), at: 5)
        }
        return blocks
    }

    private static func sentence(_ index: Int) -> String {
        sentences[index % sentences.count]
    }

    private static func inlines(_ seed: Int) -> [TestInline] {
        [
            .text(sentence(seed) + " "),
            .strong([.text("Note")]),
            .text(" that "),
            .code("retry(after:)"),
            .text(" " + sentence(seed + 1) + " Read "),
            .link("https://example.com/guide/\(seed)", [.text("the guide")]),
            .text(" and "),
            .emphasis([.text("the changelog")]),
            .text(". " + sentence(seed + 2)),
        ]
    }

    private static func list(items: Int, seed: Int) -> TestBlock {
        .list(
            TestList(
                items: (0..<items).map { item in
                    (nil, [.paragraph([.text(sentence(seed + item) + " "), .code("step\(item)")])])
                }
            )
        )
    }

    private static func table(rows: Int, columns: Int) -> [[[TestInline]]] {
        (0...rows).map { row in
            (0..<columns).map { column in
                [
                    .text(
                        row == 0
                            ? "Column \(column + 1)" : "\(row * 37 % 1000).\(column * 7 % 10) ms"
                    )
                ]
            }
        }
    }

    private static func codeLine(_ index: Int) -> String {
        let indent = String(repeating: "    ", count: index % 4)
        switch index % 5 {
        case 0:
            return indent + "func step\(index)(_ input: [Int]) -> Int {"
        case 1:
            return indent + "let total = input.reduce(0, +) * \(index)"
        case 2:
            return indent + "guard total > \(index) else { return 0 }"
        case 3:
            return indent + "return total / max(1, input.count)"
        default:
            return indent + "}"
        }
    }
}
