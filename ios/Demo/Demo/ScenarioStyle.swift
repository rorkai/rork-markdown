import RorkMarkdown
import SwiftUI

/// The Markdown styles and the layout direction of a scenario.
struct ScenarioStyle: ViewModifier {
    let scenario: DemoScenario

    func body(content: Content) -> some View {
        switch scenario {
        case .styled:
            content
                .font(.callout)
                .lineHeight(.exact(points: 22))
                .markdownBlockSpacing(12)
                .markdownHeadingStyle(CompactHeadingStyle())
                .markdownCodeBlockStyle(TealCodeBlockStyle())
                .markdownTableStyle(TealTableStyle())
                .markdownThematicBreakStyle(OrangeThematicBreakStyle())
                .markdownListStyle(TealListStyle())
                .markdownBlockQuoteStyle(OrangeQuoteStyle())
                .markdownTextAttributes(
                    AttributeContainer()
                        .font(.callout.monospaced().weight(.medium))
                        .foregroundColor(.teal)
                        .backgroundColor(.teal.opacity(0.12)),
                    for: .codeSpan
                )
                .markdownTextAttributes(
                    AttributeContainer().foregroundColor(.orange).underlineStyle(.single),
                    for: .link
                )
        case .rightToLeft:
            content.environment(\.layoutDirection, .rightToLeft)
        case .code, .readme:
            content.markdownCodeHighlighter(DemoCodeHighlighter())
        case .blocks:
            content
                .markdownCodeBlockRenderer(RainChartRenderer())
                .markdownCodeBlockRenderer(ConsoleRenderer())
        case .images:
            content.markdownImageRenderer(DemoImageRenderer())
        case .chat, .streaming, .long, .history, .tables, .math, .uikit, .sections, .rows:
            content
        }
    }
}

/// Headings one step smaller than the default, in indigo, with room above them and little below.
struct CompactHeadingStyle: MarkdownHeadingStyle {
    func makeBody(configuration: Configuration) -> MarkdownBlock {
        let font: Font =
            switch configuration.level {
            case 1: .title2.bold()
            case 2: .title3.bold()
            default: .headline
            }
        return configuration.content
            .font(font)
            .foregroundStyle(.indigo)
            .padding(.top, 6)
            .blockSpacing(6)
    }
}

/// Code blocks in a teal monospaced font, below a small teal name of their language and a line.
struct TealCodeBlockStyle: MarkdownCodeBlockStyle {
    func makeBody(configuration: Configuration) -> MarkdownCodeBlock {
        configuration.content
            .font(.caption.monospaced())
            .foregroundStyle(.teal)
            .lineHeight(.multiple(factor: 1.3))
            .contentMargins(12)
            .headerFont(.caption2.weight(.semibold))
            .headerForegroundStyle(.teal)
            .headerBorder(.teal, width: 1)
    }
}

/// Tables on a gray box, with a teal header row and no lines.
struct TealTableStyle: MarkdownTableStyle {
    func makeBody(configuration: Configuration) -> MarkdownTable {
        configuration.content
            .font(.footnote)
            .lineHeight(.normal)
            .headerFont(.caption.weight(.semibold))
            .headerForegroundStyle(.black)
            .headerBackground(.teal)
            .background(Color(.secondarySystemBackground), in: .rect(cornerRadius: 8))
            .border(.clear, width: 0)
            .cellPadding(.vertical, 6)
            .blockSpacing(20)
    }
}

/// Lists with small indents, large teal bullets and teal boxes for done tasks.
struct TealListStyle: MarkdownListStyle {
    func makeBody(configuration: Configuration) -> MarkdownList {
        configuration.content
            .indentationWidth(18)
            .markerSpacing(8)
            .markerForegroundStyle(.teal)
            .bulletSize(7)
            .tint(.teal)
            .paragraphSpacing(4)
    }
}

/// Quotes in the footnote font beside a thin orange line.
struct OrangeQuoteStyle: MarkdownBlockQuoteStyle {
    func makeBody(configuration: Configuration) -> MarkdownBlockQuote {
        configuration.content
            .font(.footnote)
            .foregroundStyle(.primary)
            .indentationWidth(12)
            .leadingBorder(.orange, width: 2)
            .paragraphSpacing(4)
    }
}

/// Orange thematic breaks with more space around them.
struct OrangeThematicBreakStyle: MarkdownThematicBreakStyle {
    func makeBody(configuration: Configuration) -> MarkdownBlock {
        configuration.content
            .foregroundStyle(.orange)
            .contentMargins(.vertical, 16)
    }
}
