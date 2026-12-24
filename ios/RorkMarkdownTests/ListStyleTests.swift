import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown

/// Lays out a reply in the style of an environment.
@MainActor
private func laidOutReply(
    of text: String,
    in environment: EnvironmentValues,
    width: CGFloat = LayoutSample.width,
    engine: TextEngine
) async -> ReplyLayout {
    let document = ReplyDocument(
        width: width,
        style: MarkdownTheme(environment: environment).layoutStyle(),
        laysOutTextWithCore: engine.laysOutTextWithCore
    )
    document.update(text: text, isComplete: true)
    await document.layout.laidOut()
    return document.layout
}

/// Returns the units of a reply laid out in the style of an environment.
@MainActor
private func units(
    of text: String,
    in environment: EnvironmentValues,
    width: CGFloat = LayoutSample.width,
    engine: TextEngine
) async -> [PlacedUnit] {
    let reply = await laidOutReply(of: text, in: environment, width: width, engine: engine)
    let units = reply.allUnits()
    #expect(units.allSatisfy { ($0.layout is CoreBlockLayout) == engine.laysOutTextWithCore })
    return units
}

extension UnitLayout {
    /// The shapes that the layout draws beside its text.
    fileprivate var shapes: [TextRectangle] {
        rectangles(lines: lines.indices, scale: 2)
    }

    /// Returns the distance from the left edge to the first letter of a word.
    fileprivate func start(of word: String) throws -> CGFloat {
        let range = (text as NSString).range(of: word)
        try #require(range.location != NSNotFound)
        return try start(ofCharacterAt: range.location)
    }

    /// Returns the distance from the left edge to a character.
    fileprivate func start(ofCharacterAt offset: Int) throws -> CGFloat {
        try #require(frames(of: [offset..<(offset + 1)]).first?.first).minX
    }
}

private struct ChatListStyle: MarkdownListStyle {
    func makeBody(configuration: Configuration) -> MarkdownList {
        configuration.content
            .indentationWidth(configuration.level > 1 ? 22 : configuration.isOrdered ? 40 : 16)
            .markerSpacing(9.7)
            .bulletSize(6.3)
            .markerForegroundStyle(.red)
            .tint(.green)
            .paragraphSpacing(3)
    }
}

@MainActor
@Test(
    "A list style places the text of each kind of item and colors the markers",
    arguments: TextEngine.allCases
)
func listStylePlacesItems(engine: TextEngine) async throws {
    var environment = EnvironmentValues()
    environment.markdownListStyle = MarkdownListStyleBox(ChatListStyle())
    let text = "- One\n  - Two\n\n- [ ] Open\n\n- [x] Done\n\nBetween\n\n1. First\n   - Last"
    let units = await units(of: text, in: environment, engine: engine)
    let words = ["One", "Two", "Open", "Done", "First", "Last"]
    let starts = try words.map { word in
        let unit = units.first { $0.layout.text.contains(word) }
        return try #require(unit).layout.start(of: word)
    }
    #expect(zip(starts, [16, 38, 25, 25, 40, 62]).allSatisfy { abs($0 - $1) < 0.01 }, "\(starts)")
    let shapes = units.flatMap(\.layout.shapes)
    let markers = shapes.map { [$0.frame.minX, $0.frame.width] }
    let expected: [[CGFloat]] = [
        [0, 6.3], [16, 6.93], [0, 15], [0, 15], [0, 15], [40, 6.93],
    ]
    #expect(
        zip(markers.joined(), expected.joined()).allSatisfy { abs($0 - $1) < 0.01 },
        "\(markers)"
    )
    #expect(
        shapes.map(\.color) == [
            UIColor(.red), UIColor(.red), UIColor(.red), UIColor(.green), .systemBackground,
            UIColor(.red),
        ]
    )
    let gaps = zip(units, units.dropFirst()).map { $1.top - $0.top - $0.layout.height }
    #expect(gaps.contains { abs($0 - 3) < 0.01 }, "\(gaps)")
}

@MainActor
@Test(
    "The text of an item keeps clear of its marker and starts every line in one place",
    arguments: TextEngine.allCases,
    [DynamicTypeSize.xSmall, .large, .accessibility5]
)
func markersKeepTheirSpace(engine: TextEngine, size: DynamicTypeSize) async throws {
    var environment = EnvironmentValues()
    environment.dynamicTypeSize = size
    var chat = environment
    chat.markdownListStyle = MarkdownListStyleBox(ChatListStyle())
    let item = "word " + LayoutSamples.latin
    let text = "- \(item)\n- [ ] \(item)\n\n1. - \(item)\n   - [x] \(item)\n     - \(item)"
    for environment in [environment, chat] {
        let style = MarkdownTheme(environment: environment).layoutStyle()
        let spacing = style.lists[level: 1, isOrdered: false].markerSpacing
        var count = 0
        for unit in await units(of: text, in: environment, engine: engine) {
            let layout = unit.layout
            let characters = layout.text as NSString
            for shape in layout.shapes where shape.kind != .checkMark {
                let index = try #require(
                    layout.lines.firstIndex { $0.bounds.maxY > shape.frame.midY }
                )
                let line = layout.start(ofLine: index)
                let word = characters.range(
                    of: "word",
                    range: NSRange(location: line, length: characters.length - line)
                )
                let start = try layout.start(ofCharacterAt: word.location)
                #expect(start - shape.frame.maxX >= spacing - 0.01, "\(shape.kind) at \(start)")
                let next = try layout.start(ofCharacterAt: layout.start(ofLine: index + 1))
                #expect(abs(next - start) < 0.01, "\(shape.kind) from \(start) to \(next)")
                count += 1
            }
        }
        #expect(count == 5)
    }
}

private struct TightListStyle: MarkdownListStyle {
    func makeBody(configuration: Configuration) -> MarkdownList {
        configuration.content.indentationWidth(0).markerSpacing(0)
    }
}

@MainActor
@Test(
    "The lines of an item start in one place when its number is a whole number of points wide",
    arguments: TextEngine.allCases
)
func numberWithoutSpacingKeepsItsTabStop(engine: TextEngine) async throws {
    var environment = EnvironmentValues()
    environment.font = .custom("Times New Roman", fixedSize: 16)
    environment.markdownListStyle = MarkdownListStyleBox(TightListStyle())
    let units = await units(of: "1. " + LayoutSamples.latin, in: environment, engine: engine)
    let layout = units[0].layout
    let text = layout.text as NSString
    let first = try layout.start(ofCharacterAt: text.range(of: "\t").location + 1)
    let second = try layout.start(ofCharacterAt: layout.start(ofLine: 1))
    #expect(first > 0 && abs(first - second) < 0.01, "\(first) and \(second)")
}

@MainActor
@Test("A bullet has the size and the place that the font of its line gives it")
func bulletBesideAHeadingHasItsFont() async throws {
    let environment = EnvironmentValues()
    let style = MarkdownTheme(environment: environment).layoutStyle()
    let text = "- # Title\n- Text"
    for engine in TextEngine.allCases {
        let units = await units(of: text, in: environment, engine: engine)
        let bullets = units.flatMap(\.layout.shapes).map(\.frame)
        let discs = [style.heading(level: 1).font, style.body.font].map(Bullet.discBounds)
        #expect(bullets.count == 2)
        for (bullet, disc) in zip(bullets, discs) {
            #expect(abs(bullet.width - max(disc.width, disc.height)) < 0.01)
            #expect(abs(bullet.midX - disc.midX) < 0.01)
        }
    }
}

private struct LevelListStyle: MarkdownListStyle {
    func makeBody(configuration: Configuration) -> MarkdownList {
        configuration.content.bulletSize(CGFloat(configuration.level))
    }
}

@Test("A list deeper than ten levels takes the look of the tenth")
@MainActor
func deepListsLookLikeTheTenthLevel() async throws {
    var environment = EnvironmentValues()
    environment.markdownListStyle = MarkdownListStyleBox(LevelListStyle())
    let text = (0..<12).map { String(repeating: "  ", count: $0) + "- Item" }
        .joined(separator: "\n")
    let units = await units(of: text, in: environment, width: 1_000, engine: .textKit)
    let sizes = units.flatMap(\.layout.shapes).map { shape in
        guard case let .bullet(bullet) = shape.kind else {
            return CGFloat.nan
        }
        return (shape.frame.width / bullet.relativeWidth).rounded()
    }
    #expect(sizes == [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 10, 10])
}

private struct ChatQuoteStyle: MarkdownBlockQuoteStyle {
    var width: CGFloat
    var borderWidth: CGFloat

    func makeBody(configuration: Configuration) -> MarkdownBlockQuote {
        configuration.content
            .font(.system(size: 30))
            .foregroundStyle(.blue)
            .indentationWidth(width)
            .leadingBorder(.red, width: borderWidth)
            .paragraphSpacing(5)
    }
}

@MainActor
@Test(
    "A block quote style places the text and the line of a quote",
    arguments: TextEngine.allCases,
    [(17, 2), (4, 10), (12, 0)] as [(CGFloat, CGFloat)]
)
func blockQuoteStylePlacesTheLine(
    engine: TextEngine,
    lengths: (indent: CGFloat, border: CGFloat)
) async throws {
    var environment = EnvironmentValues()
    environment.markdownBlockQuoteStyle = MarkdownBlockQuoteStyleBox(
        ChatQuoteStyle(width: lengths.indent, borderWidth: lengths.border)
    )
    let units = await units(of: "> One\n>\n> Two\n\n> שלום", in: environment, engine: engine)
    let quote = units[0].layout
    let start = try quote.start(of: "One")
    #expect(abs(start - max(lengths.indent, lengths.border)) < 0.01)
    let font = UIFont.systemFont(ofSize: 30)
    let distance = quote.lines[1].baseline - quote.lines[0].baseline
    #expect(abs(distance - font.lineHeight - max(0, font.leading) - 5) < 1, "\(distance)")
    let rules = [units[0], units[units.count - 1]].map(\.layout.shapes)
    guard lengths.border > 0 else {
        #expect(rules.joined().isEmpty)
        return
    }
    #expect(rules.map(\.count) == [1, 1])
    #expect(rules.joined().allSatisfy { $0.color == UIColor(.red) })
    #expect(rules.joined().allSatisfy { $0.frame.width == lengths.border })
    #expect(rules[0][0].frame.minX == 0)
    #expect(rules[1][0].frame.maxX == LayoutSample.width)
}

@MainActor
@Test(
    "A code card or a table and what lies beside it follow the styles of the lists and quotes",
    arguments: [
        "- Text\n\n  ```\n  a\n  ```",
        "- [ ] Text\n\n  ```\n  a\n  ```\n\n  Text",
        "- [x] Text\n  ```\n  a\n  ```\n  - ```\n    b\n    ```",
        "998. One\n999. Text\n\n     ```\n     a\n     ```\n\n     Text\n1000. Two",
        "1. One\n   - ```\n     a\n     ```\n     Text",
        "> Text\n>\n> ```\n> a\n> ```\n>\n> Text",
        "- > 1. Text\n  >\n  >    ```\n  >    a\n  >    ```\n  >\n  >    Text",
        "1. | a |\n   | --- |\n   | b |\n\n   Text",
        "- > Text\n  >\n  > | a |\n  > | --- |\n  > | b |\n  >\n  > Text",
    ],
    TextEngine.allCases
)
func cardFollowsTheStylesAroundIt(text: String, engine: TextEngine) async throws {
    var environment = EnvironmentValues()
    environment.markdownListStyle = MarkdownListStyleBox(ChatListStyle())
    environment.markdownBlockQuoteStyle = MarkdownBlockQuoteStyleBox(
        ChatQuoteStyle(width: 21, borderWidth: 5)
    )
    let reply = await laidOutReply(of: text, in: environment, engine: engine)
    let area = CGRect(x: 0, y: 0, width: reply.width, height: reply.height)
    let card = try #require(reply.cards(in: area).first).frame
    var rules = reply.backgrounds(in: area).filter { $0.background.cornerRadius == 0 }
        .map { TextRectangle(kind: .rule, frame: $0.frame, color: $0.background.color) }
    #expect(rules.count == (text.contains(">") ? 1 : 0))
    for unit in reply.allUnits() where unit.card == nil {
        if unit.layout.text.contains("Text") {
            let start = try unit.layout.start(of: "Text")
            #expect(abs(start - card.minX) < 0.01, "\(start) above or below \(card)")
        }
        for shape in unit.layout.shapes {
            switch shape.kind {
            case .rule:
                var rule = shape
                rule.frame.origin.y += unit.top
                rules.append(rule)
            case let .bullet(bullet):
                #expect(abs(shape.frame.width - 6.3 * bullet.relativeWidth) < 0.01)
                #expect(shape.color == UIColor(.red))
            case .checkMark:
                #expect(shape.color == .systemBackground)
            default:
                #expect(shape.color == UIColor(text.contains("[x]") ? .green : .red))
            }
        }
    }
    rules.sort { $0.frame.minY < $1.frame.minY }
    for (rule, next) in zip(rules, rules.dropFirst()) {
        #expect(rule.frame.maxY == next.frame.minY)
    }
    #expect(rules.allSatisfy { $0.color == UIColor(.red) && $0.frame.width == 5 })
    #expect(Set(rules.map(\.frame.minX)).count <= 1)
}
