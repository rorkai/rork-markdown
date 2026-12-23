@_spi(TextEngine) @testable import RorkMarkdown
import SwiftUI
import Testing
import UIKit

/// Tests the row at the top of a code block, with the name of the language, the copy button and the
/// line below them.
@MainActor
struct CodeHeaderTests {
    @Test(
        "A code block shows a common language by its name and any other word as it is written",
        arguments: [
            ("js", "JavaScript"), ("Swift", "Swift"), ("CPP", "C++"), ("tsx title=App.tsx", "TSX"),
            ("Acme-script", "Acme-script"),
        ]
    )
    func languageShowsByName(info: String, name: String) async throws {
        let card = try #require(await card(of: "```\(info)\nlet a = 1\n```"))
        #expect(card.label.text == name)
    }

    @Test("A style sets the font, the color and the line of the row, which keep the default else")
    func styleSetsTheRow() throws {
        let standard = try #require(layoutStyle { $0 }.codeHeader)
        #expect(standard.height == 36)
        #expect(standard.symbolSize == 11)
        #expect(standard.border == CodeHeaderStyle.Border(color: .separator))

        let style = layoutStyle {
            $0.contentMargins(12).headerFont(.system(size: 26)).headerForegroundStyle(.red)
                .headerBorder(.blue, width: 2)
        }
        let header = try #require(style.codeHeader)
        #expect(header.font.pointSize == 26)
        #expect(header.symbolSize == 22)
        #expect(header.color == UIColor(.red))
        #expect(header.border == CodeHeaderStyle.Border(color: UIColor(.blue), width: 2))
        #expect(style.codeBlockPadding.top == header.height + 12)

        #expect(layoutStyle { $0.headerBorder(.blue, width: 0) }.codeHeader?.border == nil)
        let hidden = layoutStyle { $0.contentMargins(12).headerVisibility(.hidden) }
        #expect(hidden.codeHeader == nil)
        #expect(hidden.codeBlockPadding.top == 12)
    }

    @Test(
        "The name shows once the line of the fence ends, and the line below it with the first code"
    )
    func rowArrivesInParts() async throws {
        #expect(try await card(of: "```java", isComplete: false) == nil)
        #expect(try await card(of: "```javascript", isComplete: false) == nil)
        let empty = try #require(await card(of: "```javascript\n", isComplete: false))
        #expect(empty.label.text == "JavaScript")
        #expect(empty.line == nil)
        let started = try #require(await card(of: "```javascript\nl", isComplete: false))
        #expect(started.line == CGRect(x: 1, y: 36 - 1.0 / 3, width: 298, height: 1.0 / 3))

        let document = ReplyDocument(width: 300, style: TextSize.standard.style)
        document.update(text: "```javascript\n", isComplete: false)
        await document.layout.laidOut()
        document.update(text: "```javascript\nl", isComplete: false)
        #expect(document.layout.cards(in: .infinite).map(\.hasCode) == [false])
        await document.layout.laidOut()
        #expect(document.layout.cards(in: .infinite).map(\.hasCode) == [true])
    }

    @Test(
        "The copy button takes touches from beside its symbol to the edge, but none on the code",
        arguments: [LayoutDirection.leftToRight, .rightToLeft],
        [4, 16]
    )
    func copyButtonTakesNearbyTouches(direction: LayoutDirection, margin: CGFloat) async throws {
        let style = layoutStyle(direction: direction) { $0.contentMargins(margin) }
        let card = try #require(await card(of: "```js\nlet a = 1\n```", style: style))
        let height = try #require(style.codeHeader?.height)
        func copies(_ distance: CGFloat, _ y: CGFloat) -> Bool {
            let x = direction == .leftToRight ? 300 - distance : distance
            return card.view.hitTest(CGPoint(x: x, y: y), with: nil) is UIButton
        }
        for y in [0, height / 2, height - 1] {
            #expect(copies(1, y))
            #expect(copies(43, y))
            #expect(!copies(60, y))
        }
        #expect(!copies(20, height))
        #expect(!copies(20, height + 8))
    }

    @Test("A number that is taller than its card stays clear of the text around it")
    func largeNumberStaysClearOfTheTextAroundIt() async throws {
        var style = TextSize.largest.style
        style.codeHeader = nil
        style.code = TextStyle(font: .systemFont(ofSize: 8), color: .label, lineHeight: .natural)
        style.codeBlockPadding = .zero
        let document = ReplyDocument(width: 300, style: style)
        document.update(text: "Text\n\n1. ```js\n   a\n   ```\n\nText", isComplete: true)
        await document.layout.laidOut()
        let units = document.layout.allUnits()
        try #require(units.map(\.isMarker) == [false, true, false, false])
        let card = try #require(document.layout.cards(in: .infinite).first)
        #expect(units[1].top >= card.frame.minY)
        #expect(units[3].top >= units[1].top + units[1].layout.height)
    }

    /// Returns the layout style of a theme whose code block style changes the default look.
    private func layoutStyle(
        direction: LayoutDirection = .leftToRight,
        _ change: @escaping (MarkdownCodeBlock) -> MarkdownCodeBlock
    ) -> LayoutStyle {
        var environment = EnvironmentValues()
        environment.layoutDirection = direction
        environment.markdownCodeBlockStyle = MarkdownCodeBlockStyleBox(ChangedStyle(change: change))
        return MarkdownTheme(environment: environment).layoutStyle()
    }

    /// Returns the card of a reply that starts with a code block, or `nil` for a reply without one.
    private func card(
        of text: String,
        isComplete: Bool = true,
        style: LayoutStyle = TextSize.standard.style
    ) async throws -> (view: CardView, label: UILabel, line: CGRect?)? {
        let document = ReplyDocument(width: 300, style: style)
        document.update(text: text, isComplete: isComplete)
        await document.layout.laidOut()
        let bounds = CGRect(x: 0, y: 0, width: 300, height: 400)
        guard let block = document.layout.cards(in: bounds).first else {
            return nil
        }
        let view = CardView(frame: .zero)
        let traits = UITraitCollection(displayScale: 3)
        view.configure(block, frame: block.frame, contentOffset: 0, traits: traits)
        let label = try #require(view.subviews.lazy.compactMap { $0 as? UILabel }.first)
        let color = style.codeHeader?.border?.color
        let line = view.subviews.first {
            !$0.isHidden && $0.backgroundColor == color && color != nil
        }
        return (view, label, line?.frame)
    }
}

private struct ChangedStyle: MarkdownCodeBlockStyle {
    let change: (MarkdownCodeBlock) -> MarkdownCodeBlock

    func makeBody(configuration: Configuration) -> MarkdownCodeBlock {
        change(configuration.content)
    }
}
