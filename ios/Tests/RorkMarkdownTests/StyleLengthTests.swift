import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown

/// A number that an app can set in the style of a document.
struct StyleNumber: CustomTestStringConvertible, Sendable {
    let testDescription: String
    let set: @MainActor @Sendable (_ value: CGFloat, _ environment: inout EnvironmentValues) -> Void

    init(
        _ name: String,
        set: @escaping @MainActor @Sendable (CGFloat, inout EnvironmentValues) -> Void
    ) {
        testDescription = name
        self.set = set
    }

    static let all = text + blocks + codeBlocks + tables + lists + quotes

    private static let text = [
        StyleNumber("block spacing") { $1.markdownBlockSpacing = $0 },
        StyleNumber("font size") { $1.font = .system(size: $0) },
        StyleNumber("exact line height") { $1.lineHeight = .exact(points: $0) },
        StyleNumber("multiple of a line height") { $1.lineHeight = .multiple(factor: $0) },
        StyleNumber("leading of a line height") { $1.lineHeight = .leading(increase: $0) },
        StyleNumber("font size of code spans") { value, environment in
            var attributes = AttributeContainer()
            attributes.swiftUI.font = .system(size: value)
            environment.markdownTextAttributes[.codeSpan] = attributes
        },
    ]

    /// The numbers of headings, display formulas and thematic breaks, which one value sets in all
    /// three.
    private static let blocks: [StyleNumber] = {
        func number(
            _ name: String,
            _ change: @escaping @Sendable (MarkdownBlock, CGFloat) -> MarkdownBlock
        ) -> StyleNumber {
            StyleNumber(name) { value, environment in
                let style = BlockStyle { change($0, value) }
                environment.markdownHeadingStyle = MarkdownHeadingStyleBox(style)
                environment.markdownMathBlockStyle = MarkdownMathBlockStyleBox(style)
                environment.markdownThematicBreakStyle = MarkdownThematicBreakStyleBox(style)
            }
        }
        return [
            number("spacing of a block") { $0.blockSpacing($1) },
            number("padding of a block") { $0.padding($1) },
            number("content margins of a block") { $0.contentMargins($1).background(.yellow) },
            number("corner radius of a block") {
                $0.background(.yellow, in: RoundedRectangle(cornerRadius: $1))
            },
            number("border of a block") { $0.border(.red, width: $1) },
            number("lower border of a block") { $0.border(.red, width: $1, edges: .bottom) },
            number("font size of a block") { $0.font(.system(size: $1)) },
            number("line height of a block") { $0.lineHeight(.exact(points: $1)) },
        ]
    }()

    private static let codeBlocks: [StyleNumber] = {
        func number(
            _ name: String,
            _ change: @escaping @Sendable (MarkdownCodeBlock, CGFloat) -> MarkdownCodeBlock
        ) -> StyleNumber {
            StyleNumber(name) { value, environment in
                let style = CodeStyle { change($0, value) }
                environment.markdownCodeBlockStyle = MarkdownCodeBlockStyleBox(style)
            }
        }
        return [
            number("spacing of code") { $0.blockSpacing($1) },
            number("padding of code") { $0.padding($1) },
            number("content margins of code") { $0.contentMargins($1) },
            number("corner radius of code") {
                $0.background(.yellow, in: RoundedRectangle(cornerRadius: $1))
            },
            number("border of code") { $0.border(.red, width: $1) },
            number("border of a code header") { $0.headerBorder(.red, width: $1) },
            number("font size of a code header") { $0.headerFont(.system(size: $1)) },
            number("font size of code") { $0.font(.system(size: $1)) },
            number("line height of code") { $0.lineHeight(.multiple(factor: $1)) },
        ]
    }()

    private static let tables: [StyleNumber] = {
        func number(
            _ name: String,
            _ change: @escaping @Sendable (MarkdownTable, CGFloat) -> MarkdownTable
        ) -> StyleNumber {
            StyleNumber(name) { value, environment in
                let style = TableLook { change($0, value) }
                environment.markdownTableStyle = MarkdownTableStyleBox(style)
            }
        }
        return [
            number("spacing of tables") { $0.blockSpacing($1) },
            number("padding of cells") { $0.cellPadding(.all, $1) },
            number("corner radius of tables") {
                $0.background(.yellow, in: RoundedRectangle(cornerRadius: $1))
            },
            number("border of tables") { $0.border(.red, width: $1) },
            number("font size of tables") { $0.font(.system(size: $1)) },
            number("font size of table headers") { $0.headerFont(.system(size: $1)) },
            number("line height of tables") { $0.lineHeight(.multiple(factor: $1)) },
        ]
    }()

    private static let lists: [StyleNumber] = {
        func number(
            _ name: String,
            _ change: @escaping @Sendable (MarkdownList, CGFloat) -> MarkdownList
        ) -> StyleNumber {
            StyleNumber(name) { value, environment in
                let style = ListLook { change($0, value) }
                environment.markdownListStyle = MarkdownListStyleBox(style)
            }
        }
        return [
            number("indentation of lists") { $0.indentationWidth($1) },
            number("marker spacing of lists") { $0.markerSpacing($1) },
            number("bullet size of lists") { $0.bulletSize($1) },
            number("paragraph spacing of lists") { $0.paragraphSpacing($1) },
        ]
    }()

    private static let quotes: [StyleNumber] = {
        func number(
            _ name: String,
            _ change: @escaping @Sendable (MarkdownBlockQuote, CGFloat) -> MarkdownBlockQuote
        ) -> StyleNumber {
            StyleNumber(name) { value, environment in
                let style = QuoteLook { change($0, value) }
                environment.markdownBlockQuoteStyle = MarkdownBlockQuoteStyleBox(style)
            }
        }
        return [
            number("indentation of quotes") { $0.indentationWidth($1) },
            number("border of quotes") { $0.leadingBorder(.red, width: $1) },
            number("paragraph spacing of quotes") { $0.paragraphSpacing($1) },
            number("font size of quotes") { $0.font(.system(size: $1)) },
            number("line height of quotes") { $0.lineHeight(.leading(increase: $1)) },
        ]
    }()
}

private struct BlockStyle: MarkdownHeadingStyle, MarkdownMathBlockStyle,
    MarkdownThematicBreakStyle
{
    let change: @Sendable (MarkdownBlock) -> MarkdownBlock

    func makeBody(configuration: MarkdownHeadingStyleConfiguration) -> MarkdownBlock {
        change(configuration.content)
    }

    func makeBody(configuration: MarkdownMathBlockStyleConfiguration) -> MarkdownBlock {
        change(configuration.content)
    }

    func makeBody(configuration: MarkdownThematicBreakStyleConfiguration) -> MarkdownBlock {
        change(configuration.content)
    }
}

private struct CodeStyle: MarkdownCodeBlockStyle {
    let change: @Sendable (MarkdownCodeBlock) -> MarkdownCodeBlock

    func makeBody(configuration: Configuration) -> MarkdownCodeBlock {
        change(configuration.content)
    }
}

private struct TableLook: MarkdownTableStyle {
    let change: @Sendable (MarkdownTable) -> MarkdownTable

    func makeBody(configuration: Configuration) -> MarkdownTable { change(configuration.content) }
}

private struct ListLook: MarkdownListStyle {
    let change: @Sendable (MarkdownList) -> MarkdownList

    func makeBody(configuration: Configuration) -> MarkdownList { change(configuration.content) }
}

private struct QuoteLook: MarkdownBlockQuoteStyle {
    let change: @Sendable (MarkdownBlockQuote) -> MarkdownBlockQuote

    func makeBody(configuration: Configuration) -> MarkdownBlockQuote {
        change(configuration.content)
    }
}

private let styledText = """
    # A heading

    Some text with `code`.

    - One

    - Two

    > A quote
    >
    > | c | d |
    > |---|---|
    > | 1 | 2 |

    ```swift
    let a = 1
    let b = 2
    ```

    | a | b |
    |---|---|
    | 1 | 2 |

    $$
    x^2
    $$

    ---

    The end.
    """

@MainActor
@Test(
    "Every number that a style can get gives a document with an end",
    arguments: StyleNumber.all
)
func styleNumberKeepsTheHeightFinite(number: StyleNumber) async throws {
    for value: CGFloat in [
        .infinity, .nan, -.infinity, -10, 1e300, .greatestFiniteMagnitude,
    ] {
        var environment = EnvironmentValues()
        number.set(value, &environment)
        let hosted = try await HostedSurface(
            text: styledText,
            style: MarkdownTheme(environment: environment).layoutStyle(),
            mathDelimiters: .all
        )
        let layout = hosted.document.layout
        #expect(layout.height.isFinite && layout.height > 100, "\(value) gives \(layout.height)")
        #expect(layout.allFragments().count > 10, "\(value)")
    }
}

@MainActor
@Test("A number of a style that is not a length counts as none, and an endless one as the longest")
func styleNumbersOutOfRange() {
    func spacing(_ value: CGFloat) -> CGFloat {
        var environment = EnvironmentValues()
        environment.markdownBlockSpacing = value
        return MarkdownTheme(environment: environment).layoutStyle().blockSpacing
    }
    #expect(spacing(12.5) == 12.5)
    #expect([-3, -.infinity, .nan].map(spacing) == [0, 0, 0])
    #expect([1e300, .infinity].map(spacing) == [1_000_000, 1_000_000])
}

@MainActor
@Test("A document whose style the core refuses shows nothing, and its view stops asking for it")
func refusedStyleShowsNothing() async throws {
    var style = TextSize.standard.style
    style.blockSpacing = .infinity
    #expect(CoreDocumentStyle(style).makePointer() == nil)
    let hosted = try await HostedSurface(text: "One\n\nTwo", style: style)
    #expect(hosted.document.layout.height == 0)
    #expect(hosted.tiles.isEmpty)
    await hosted.update(text: "One\n\nTwo\n\nThree", isComplete: true)
    #expect(hosted.tiles.isEmpty)
}

@MainActor
@Test(
    "Two environments with the same number give equal themes, also if it is not equal to itself",
    arguments: StyleNumber.all
)
func environmentsWithOneNumberGiveEqualThemes(number: StyleNumber) {
    let environments = (0..<2).map { _ in
        var environment = EnvironmentValues()
        number.set(.nan, &environment)
        return environment
    }
    let themes = environments.map { MarkdownTheme(environment: $0) }
    #expect(themes[0] == themes[1])
    #expect(MarkdownStyleInputs(environments[0]) == MarkdownStyleInputs(environments[0]))
}
