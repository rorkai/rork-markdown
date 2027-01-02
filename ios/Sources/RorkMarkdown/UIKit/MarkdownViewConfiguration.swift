public import SwiftUI
public import UIKit

extension MarkdownView {
    /// The fonts, colors, styles and renderers of a Markdown view.
    ///
    /// Create one for all views that look alike and give each of them the same value. A view that
    /// gets the value that it has already does no work.
    ///
    /// ```swift
    /// var configuration = MarkdownView.Configuration()
    /// configuration.font = .preferredFont(forTextStyle: .callout)
    /// configuration.blockSpacing = 12
    /// configuration.headingStyle = CompactHeadings()
    /// markdownView.configuration = configuration
    /// ```
    ///
    /// The view takes the text size, the Bold Text setting and the layout direction from its trait
    /// collection. The styles are the ones that a ``Markdown`` view takes from its environment, so
    /// one type serves both. A style returns SwiftUI fonts and colors and no view, so it costs a
    /// UIKit app nothing for each row.
    @MainActor
    public struct Configuration {
        /// The font of the text.
        ///
        /// A font that a label scales with the text size of the reader scales here too, such as one
        /// from `UIFont.preferredFont(forTextStyle:)` or `UIFontMetrics`. The default is the body
        /// text style.
        public var font = UIFont.preferredFont(forTextStyle: .body) {
            didSet { appearances = Appearances() }
        }

        /// The color of the text, or `nil` for the label color of the system.
        public var textColor: UIColor? {
            didSet { appearances = Appearances() }
        }

        /// The distance between the lines of the text, or `nil` for the one of the font.
        public var lineHeight: AttributedString.LineHeight? {
            didSet { appearances = Appearances() }
        }

        /// The distance in points between two blocks, such as a paragraph and the list after it.
        ///
        /// It is `nil` for the default, which is 8 points at the default text size and grows with it.
        public var blockSpacing: CGFloat? {
            didSet { appearances = Appearances() }
        }

        /// The attributes of links, code spans and formulas in the text.
        ///
        /// The view reads the font, the foreground color, the background color and the underline style
        /// of the UIKit attributes, or those of the SwiftUI attributes that have no UIKit value. It
        /// ignores the others. Attributes for ``MarkdownInlineElement/text`` take the place of
        /// ``font`` and ``textColor``.
        ///
        /// ```swift
        /// configuration.textAttributes[.link] = AttributeContainer().foregroundColor(.systemOrange)
        /// ```
        public var textAttributes: [MarkdownInlineElement: AttributeContainer] = [:] {
            didSet { appearances = Appearances() }
        }

        /// The style of headings, or `nil` for the default look.
        public var headingStyle: (any MarkdownHeadingStyle)? {
            didSet { appearances = Appearances() }
        }

        /// The style of code blocks, or `nil` for the default look.
        public var codeBlockStyle: (any MarkdownCodeBlockStyle)? {
            didSet { appearances = Appearances() }
        }

        /// The style of display formulas, or `nil` for the default look.
        public var mathBlockStyle: (any MarkdownMathBlockStyle)? {
            didSet { appearances = Appearances() }
        }

        /// The style of tables, or `nil` for the default look.
        public var tableStyle: (any MarkdownTableStyle)? {
            didSet { appearances = Appearances() }
        }

        /// The style of thematic breaks, or `nil` for the default look.
        public var thematicBreakStyle: (any MarkdownThematicBreakStyle)? {
            didSet { appearances = Appearances() }
        }

        /// The style of lists, or `nil` for the default look.
        public var listStyle: (any MarkdownListStyle)? {
            didSet { appearances = Appearances() }
        }

        /// The style of block quotes, or `nil` for the default look.
        public var blockQuoteStyle: (any MarkdownBlockQuoteStyle)? {
            didSet { appearances = Appearances() }
        }

        /// The highlighter that colors code blocks, or `nil` for code in one color.
        public var codeHighlighter: (any MarkdownCodeHighlighter)? {
            didSet { appearances = Appearances() }
        }

        /// The renderer that draws images, or `nil` to show their alternative text.
        ///
        /// Its view is a SwiftUI view, so each image near the screen gets a hosting controller.
        public var imageRenderer: (any MarkdownImageRenderer)? {
            didSet { appearances = Appearances() }
        }

        private var codeBlockRenderers: [CodeBlockRenderer] = [] {
            didSet { appearances = Appearances() }
        }

        /// What the configuration gives the documents of its views, which its copies share.
        private var appearances = Appearances()

        /// Creates a configuration with the default look.
        public init() {}

        /// Adds a renderer that draws code blocks with a UIKit view of the app.
        ///
        /// The view asks the renderers in the order in which you add them, and the first one that
        /// draws the language of a block draws the block.
        ///
        /// - Parameter renderer: The renderer.
        public mutating func addCodeBlockRenderer(
            _ renderer: some MarkdownCodeBlockUIViewRepresentable
        ) {
            codeBlockRenderers.append(CodeBlockRenderer(renderer))
        }

        /// Adds a renderer that draws finished code blocks with a SwiftUI view of the app.
        ///
        /// Each block near the screen gets a hosting controller. In a list that scrolls fast, a
        /// ``MarkdownCodeBlockUIViewRepresentable`` costs less.
        ///
        /// - Parameter renderer: The renderer.
        public mutating func addCodeBlockRenderer(_ renderer: some MarkdownCodeBlockRenderer) {
            codeBlockRenderers.append(CodeBlockRenderer(renderer))
        }

        /// Adds a renderer that draws code blocks with a SwiftUI view of the app, also while they
        /// arrive.
        ///
        /// Each block near the screen gets a hosting controller. In a list that scrolls fast, a
        /// ``MarkdownCodeBlockUIViewRepresentable`` costs less.
        ///
        /// - Parameter renderer: The renderer.
        public mutating func addCodeBlockRenderer(
            _ renderer: some MarkdownStreamingCodeBlockRenderer
        ) {
            codeBlockRenderers.append(CodeBlockRenderer(renderer))
        }
    }
}

extension MarkdownView.Configuration {
    /// The traits that the look of a document depends on.
    private struct Traits: Hashable {
        let contentSizeCategory: UIContentSizeCategory
        let legibilityWeight: UILegibilityWeight
        let layoutDirection: UITraitEnvironmentLayoutDirection

        init(_ traitCollection: UITraitCollection) {
            contentSizeCategory = traitCollection.preferredContentSizeCategory
            legibilityWeight = traitCollection.legibilityWeight
            layoutDirection = traitCollection.layoutDirection
        }
    }

    /// The looks that a configuration has in the traits that its views had so far.
    ///
    /// The views of a list share a configuration, so the styles run once for all of them.
    @MainActor
    private final class Appearances {
        var byTraits: [Traits: DocumentAppearance] = [:]
    }

    /// Returns whether the other configuration is this one or an unchanged copy of it.
    package func isSame(as other: Self) -> Bool {
        appearances === other.appearances
    }

    /// Returns the look that the configuration gives a document in some traits.
    package func appearance(compatibleWith traitCollection: UITraitCollection) -> DocumentAppearance
    {
        let traits = Traits(traitCollection)
        if let appearance = appearances.byTraits[traits] {
            return appearance
        }
        let appearance = DocumentAppearance(
            theme: theme(compatibleWith: traitCollection),
            codeHighlighter: codeHighlighter.map { CodeHighlighter($0) },
            codeBlockRenderers: codeBlockRenderers,
            imageRenderer: imageRenderer.map { ImageRenderer($0) }
        )
        appearances.byTraits[traits] = appearance
        return appearance
    }

    /// Runs the styles and gives the fonts the size that they have in some traits.
    private func theme(compatibleWith traitCollection: UITraitCollection) -> MarkdownTheme {
        var environment = EnvironmentValues()
        environment.dynamicTypeSize =
            DynamicTypeSize(traitCollection.preferredContentSizeCategory) ?? .large
        environment.legibilityWeight = LegibilityWeight(traitCollection.legibilityWeight)
        environment.layoutDirection =
            LayoutDirection(traitCollection.layoutDirection) ?? .leftToRight
        environment.lineHeight = lineHeight
        environment.markdownBlockSpacing = blockSpacing
        environment.markdownHeadingStyle = headingStyle.map { MarkdownHeadingStyleBox($0) }
        environment.markdownCodeBlockStyle = codeBlockStyle.map { MarkdownCodeBlockStyleBox($0) }
        environment.markdownMathBlockStyle = mathBlockStyle.map { MarkdownMathBlockStyleBox($0) }
        environment.markdownTableStyle = tableStyle.map { MarkdownTableStyleBox($0) }
        environment.markdownThematicBreakStyle = thematicBreakStyle.map {
            MarkdownThematicBreakStyleBox($0)
        }
        environment.markdownListStyle = listStyle.map { MarkdownListStyleBox($0) }
        environment.markdownBlockQuoteStyle = blockQuoteStyle.map { MarkdownBlockQuoteStyleBox($0) }
        var attributes = textAttributes.mapValues { $0.withSwiftUIValues }
        if let textColor {
            let color = AttributeContainer().foregroundColor(Color(uiColor: textColor))
            attributes[.text] = color.merging(attributes[.text] ?? AttributeContainer())
        }
        environment.markdownTextAttributes = attributes
        var theme = MarkdownTheme(environment: environment)
        theme.scaledFonts = textAttributes.compactMapValues { $0.uiKit.font }
        let textFont = theme.textAttributes[.text]?.swiftUI.font
        if textAttributes[.text]?.uiKit.font == nil, textFont == nil {
            theme.scaledFonts[.text] = font
        }
        theme.scaledFonts = theme.scaledFonts.mapValues { $0.scaled(for: traitCollection) }
        return theme
    }
}

extension AttributeContainer {
    /// The attributes with the colors and the underline of UIKit in the SwiftUI scope, where the
    /// styles of a document look for them.
    fileprivate var withSwiftUIValues: AttributeContainer {
        var attributes = self
        if let color = self.uiKit.foregroundColor {
            attributes.swiftUI.foregroundColor = Color(uiColor: color)
        }
        if let color = self.uiKit.backgroundColor {
            attributes.swiftUI.backgroundColor = Color(uiColor: color)
        }
        if let underline = self.uiKit.underlineStyle, !underline.isEmpty {
            attributes.swiftUI.underlineStyle = .single
        }
        return attributes
    }
}

extension UIFont {
    /// Returns the font that a label with this font shows in some traits.
    ///
    /// A label scales fonts of a text style and fonts of `UIFontMetrics` with the text size, and it
    /// makes them bolder for the Bold Text setting. UIKit has no other public API that scales a font
    /// of `UIFontMetrics` again. A SwiftUI `Font` made from a `UIFont` keeps the size that the font
    /// has now (iOS 27.2 simulator, 2026-12-29).
    @MainActor
    fileprivate func scaled(for traitCollection: UITraitCollection) -> UIFont {
        let label = UILabel()
        label.adjustsFontForContentSizeCategory = true
        label.font = self
        label.traitOverrides.preferredContentSizeCategory =
            traitCollection.preferredContentSizeCategory
        label.traitOverrides.legibilityWeight = traitCollection.legibilityWeight
        label.updateTraitsIfNeeded()
        return label.font
    }
}
