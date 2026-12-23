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
        case .code:
            content.markdownCodeHighlighter(DemoCodeHighlighter())
        case .blocks:
            content
                .markdownCodeBlockRenderer(RainChartRenderer())
                .markdownCodeBlockRenderer(ConsoleRenderer())
        case .images:
            content.markdownImageRenderer(DemoImageRenderer())
        case .chat, .streaming, .long, .history, .tables, .math:
            content
        }
    }
}

/// Headings one step smaller than the default, in the accent color, with room above them.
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
    }
}

/// Code blocks in a teal monospaced font with space around them.
struct TealCodeBlockStyle: MarkdownCodeBlockStyle {
    func makeBody(configuration: Configuration) -> MarkdownBlock {
        configuration.content
            .font(.caption.monospaced())
            .foregroundStyle(.teal)
            .lineHeight(.multiple(factor: 1.3))
            .padding(.all, 4)
    }
}
