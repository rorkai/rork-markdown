public import SwiftUI
import UIKit

/// The parts of a view's environment that its layout style depends on.
///
/// Two inputs are equal when they give the same layout style. Styles compare by the identity of
/// their boxes, because a style itself need not be equatable.
@MainActor
struct MarkdownStyleInputs: Equatable {
    var font: Font?
    var lineHeight: AttributedString.LineHeight?
    var fontContext: Font.Context
    var dynamicTypeSize: DynamicTypeSize
    var legibilityWeight: LegibilityWeight?
    var blockSpacing: CGFloat?
    var textAttributes: [MarkdownInlineElement: AttributeContainer]
    var headingStyle: MarkdownHeadingStyleBox?
    var codeBlockStyle: MarkdownCodeBlockStyleBox?
    var mathBlockStyle: MarkdownMathBlockStyleBox?
    var tableStyle: MarkdownTableStyleBox?
    var thematicBreakStyle: MarkdownThematicBreakStyleBox?
    var listStyle: MarkdownListStyleBox?
    var blockQuoteStyle: MarkdownBlockQuoteStyleBox?
    var layoutDirection: LayoutDirection

    /// Reads the environment, without the numbers in it that no layout can use.
    ///
    /// The context that resolves fonts holds the font of the environment too, so a font that is not
    /// equal to itself leaves the environment before the context is read.
    init(_ environment: EnvironmentValues) {
        var environment = environment
        if environment.font != environment.font {
            environment.font = nil
        }
        font = environment.font
        lineHeight = environment.lineHeight.equalToItself
        fontContext = environment.fontResolutionContext
        dynamicTypeSize = environment.dynamicTypeSize
        legibilityWeight = environment.legibilityWeight
        blockSpacing = environment.markdownBlockSpacing.map { .styleLength($0) }
        textAttributes = environment.markdownTextAttributes
        headingStyle = environment.markdownHeadingStyle
        codeBlockStyle = environment.markdownCodeBlockStyle
        mathBlockStyle = environment.markdownMathBlockStyle
        tableStyle = environment.markdownTableStyle
        thematicBreakStyle = environment.markdownThematicBreakStyle
        listStyle = environment.markdownListStyle
        blockQuoteStyle = environment.markdownBlockQuoteStyle
        layoutDirection = environment.layoutDirection
        for (element, attributes) in textAttributes {
            if let font = attributes.swiftUI.font, font != font {
                textAttributes[element]?.swiftUI.font = nil
            }
        }
    }

    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.font == rhs.font && lhs.lineHeight == rhs.lineHeight
            && lhs.fontContext == rhs.fontContext && lhs.dynamicTypeSize == rhs.dynamicTypeSize
            && lhs.legibilityWeight == rhs.legibilityWeight
            && lhs.blockSpacing == rhs.blockSpacing && lhs.textAttributes == rhs.textAttributes
            && lhs.headingStyle === rhs.headingStyle && lhs.codeBlockStyle === rhs.codeBlockStyle
            && lhs.mathBlockStyle === rhs.mathBlockStyle
            && lhs.tableStyle === rhs.tableStyle
            && lhs.thematicBreakStyle === rhs.thematicBreakStyle
            && lhs.listStyle === rhs.listStyle && lhs.blockQuoteStyle === rhs.blockQuoteStyle
            && lhs.layoutDirection == rhs.layoutDirection
    }
}

/// The fonts, colors and spacing of a Markdown document.
///
/// A theme holds the font, the line height, the Dynamic Type size, the Bold Text setting and the
/// layout direction that a ``Markdown`` view reads from its environment, and the styles that the
/// view's modifiers set. Build one from the environment that your rows have, so a
/// ``MarkdownDocument`` lays out its text as the ``Markdown`` view in the row draws it.
///
/// A document lays out again only when its theme changes, so a theme that you build again from
/// the same environment costs no layout.
@_spi(TextEngine) public struct MarkdownTheme: Equatable {
    var font: Font
    var lineHeight: AttributedString.LineHeight?
    var fontContext: Font.Context
    var dynamicTypeSize: DynamicTypeSize
    var legibilityWeight: LegibilityWeight?
    var blockSpacing: CGFloat?
    var textAttributes: [MarkdownInlineElement: AttributeContainer]

    /// The UIKit fonts of text elements, which have the size for ``dynamicTypeSize`` already.
    ///
    /// They take the place of ``font`` and of the fonts in ``textAttributes``. SwiftUI would undo
    /// the bold face that UIKit gives them for the Bold Text setting.
    var scaledFonts: [MarkdownInlineElement: UIFont] = [:]

    var headings: [MarkdownBlock]
    var codeBlock: MarkdownCodeBlock
    var mathBlock: MarkdownBlock
    var table: MarkdownTable
    var thematicBreak: MarkdownBlock

    /// The looks of bulleted lists at each level.
    var bulletedLists: [MarkdownList]

    /// The looks of ordered lists at each level.
    var orderedLists: [MarkdownList]

    var blockQuote: MarkdownBlockQuote
    var layoutDirection: LayoutDirection

    /// The default look of headings at levels 1 to 6.
    static let defaultHeadings = [
        Font.title.bold(), Font.title2.bold(), Font.title3.weight(.semibold),
        Font.headline, Font.subheadline.weight(.semibold), Font.footnote.weight(.semibold),
    ].map { MarkdownBlock(font: $0) }

    /// Returns the default look of code blocks at a text size and legibility weight.
    ///
    /// It is the look that ``LayoutStyle/standard(for:)`` gives code blocks, in SwiftUI values, so
    /// that a code block style changes it the way it changes any block. The row with the language has
    /// no value here, and ``layoutStyle()`` keeps its default look for what the style leaves open.
    @MainActor
    static func defaultCodeBlock(
        for dynamicTypeSize: DynamicTypeSize,
        legibilityWeight: LegibilityWeight?
    ) -> MarkdownCodeBlock {
        let traits = traits(for: dynamicTypeSize, legibilityWeight: legibilityWeight)
        let font = LayoutStyle.codeFont(for: traits)
        let insets = LayoutStyle.codeBlockInsets
        let card = LayoutStyle.codeBlockCard
        return MarkdownCodeBlock()
            .font(Font(font as CTFont))
            .foregroundStyle(Color(uiColor: LayoutStyle.codeTextColor))
            .lineHeight(.exact(points: LayoutStyle.codeLineDistance(for: font)))
            .padding(.top, insets.top)
            .padding(.leading, insets.left)
            .padding(.bottom, insets.bottom)
            .padding(.trailing, insets.right)
            .background(Color(uiColor: card.color), in: .rect(cornerRadius: card.cornerRadius))
            .border(Color(uiColor: card.borderColor), width: card.borderWidth)
    }

    /// The default look of display formulas, which is the look that ``LayoutStyle/standard(for:)``
    /// gives them.
    static let defaultMathBlock = MarkdownBlock()
        .padding(.top, LayoutStyle.mathBlockInsets.top)
        .padding(.bottom, LayoutStyle.mathBlockInsets.bottom)

    /// The default look of tables, which is ``LayoutStyle/standardTable`` in SwiftUI values, so that
    /// a table style can change it.
    static var defaultTable: MarkdownTable {
        let standard = LayoutStyle.standardTable
        return MarkdownTable(
            headerBackgroundColor: Color(uiColor: standard.headerBackground),
            backgroundColor: Color(uiColor: standard.card.color),
            cornerRadius: standard.card.cornerRadius,
            borderColor: Color(uiColor: standard.card.borderColor),
            borderWidth: standard.card.borderWidth,
            cellTopPadding: standard.cellPadding.top,
            cellLeadingPadding: standard.cellPadding.left,
            cellBottomPadding: standard.cellPadding.bottom,
            cellTrailingPadding: standard.cellPadding.right
        )
    }

    /// Returns the default look of thematic breaks at a text size, which is the look that
    /// ``LayoutStyle/standard(for:)`` gives them.
    @MainActor
    static func defaultThematicBreak(for dynamicTypeSize: DynamicTypeSize) -> MarkdownBlock {
        let traits = traits(for: dynamicTypeSize, legibilityWeight: nil)
        let insets = LayoutStyle.thematicBreakInsets(for: traits)
        return MarkdownBlock()
            .foregroundStyle(Color(uiColor: LayoutStyle.standardThematicBreakColor))
            .padding(.top, insets.top)
            .padding(.bottom, insets.bottom)
    }

    @MainActor
    private static func traits(
        for dynamicTypeSize: DynamicTypeSize,
        legibilityWeight: LegibilityWeight?
    ) -> UITraitCollection {
        UITraitCollection { traits in
            traits.preferredContentSizeCategory = UIContentSizeCategory(dynamicTypeSize)
            if let legibilityWeight {
                traits.legibilityWeight = UILegibilityWeight(legibilityWeight)
            }
        }
    }

    /// Creates the theme that a ``Markdown`` view uses in an environment.
    ///
    /// In a SwiftUI view, read the environment with `@Environment(\.self)` below the modifiers
    /// that style your rows. In UIKit, start from `EnvironmentValues()` and set the values that
    /// differ from the defaults, such as `dynamicTypeSize` from the trait collection.
    ///
    /// - Parameter environment: The environment of the views that show the documents.
    @MainActor
    public init(environment: EnvironmentValues) {
        self.init(MarkdownStyleInputs(environment))
    }

    /// Runs the styles of the environment.
    @MainActor
    init(_ inputs: MarkdownStyleInputs) {
        font = inputs.font ?? .body
        lineHeight = inputs.lineHeight
        fontContext = inputs.fontContext
        dynamicTypeSize = inputs.dynamicTypeSize
        legibilityWeight = inputs.legibilityWeight
        blockSpacing = inputs.blockSpacing
        textAttributes = inputs.textAttributes
        layoutDirection = inputs.layoutDirection
        headings = Self.defaultHeadings.enumerated().map { index, content in
            let configuration = MarkdownHeadingStyleConfiguration(
                level: index + 1,
                content: content
            )
            return inputs.headingStyle?.makeBody(configuration: configuration).limited() ?? content
        }
        let code = Self.defaultCodeBlock(
            for: inputs.dynamicTypeSize,
            legibilityWeight: inputs.legibilityWeight
        )
        codeBlock =
            inputs.codeBlockStyle?.makeBody(
                configuration: MarkdownCodeBlockStyleConfiguration(content: code)
            ).limited() ?? code
        mathBlock =
            inputs.mathBlockStyle?.makeBody(
                configuration: MarkdownMathBlockStyleConfiguration(content: Self.defaultMathBlock)
            ).limited() ?? Self.defaultMathBlock
        table =
            inputs.tableStyle?.makeBody(
                configuration: MarkdownTableStyleConfiguration(content: Self.defaultTable)
            ).limited() ?? Self.defaultTable
        let rule = Self.defaultThematicBreak(for: inputs.dynamicTypeSize)
        thematicBreak =
            inputs.thematicBreakStyle?.makeBody(
                configuration: MarkdownThematicBreakStyleConfiguration(content: rule)
            ).limited() ?? rule
        func lists(isOrdered: Bool) -> [MarkdownList] {
            (1...ListStyles.levelCount).map { level in
                let configuration = MarkdownListStyleConfiguration(
                    content: MarkdownList(),
                    level: level,
                    isOrdered: isOrdered
                )
                return inputs.listStyle?.makeBody(configuration: configuration).limited()
                    ?? MarkdownList()
            }
        }
        bulletedLists = lists(isOrdered: false)
        orderedLists = lists(isOrdered: true)
        blockQuote =
            inputs.blockQuoteStyle?.makeBody(
                configuration: MarkdownBlockQuoteStyleConfiguration(content: MarkdownBlockQuote())
            ).limited() ?? MarkdownBlockQuote()
    }

    /// Returns the layout style of the theme.
    ///
    /// Colors become dynamic UIKit colors, so a change of appearance or contrast draws the
    /// document again without a new layout.
    @MainActor
    func layoutStyle() -> LayoutStyle {
        let traits = Self.traits(for: dynamicTypeSize, legibilityWeight: legibilityWeight)
        var style = LayoutStyle.standard(for: traits)
        let text = textAttributes[.text]?.swiftUI
        let bodyColor = text?.foregroundColor.map { UIColor($0) } ?? style.body.color
        let bodyRule = lineHeight.map(LineHeightRule.init) ?? .natural
        style.body = TextStyle(
            font: scaledFonts[.text].map(drawableFont) ?? uiFont(text?.font ?? font),
            color: bodyColor,
            lineHeight: bodyRule
        )
        func textStyle(_ block: MarkdownBlock) -> TextStyle {
            TextStyle(
                font: block.font.map(uiFont) ?? style.body.font,
                color: block.foregroundColor.map { UIColor($0) } ?? bodyColor,
                lineHeight: block.lineHeight.map(LineHeightRule.init) ?? bodyRule
            )
        }
        style.headings = headings.map(textStyle)
        style.headingPadding = headings.map { $0.padding(in: layoutDirection) }
        style.headingBackgrounds = headings.map { $0.background(in: layoutDirection) }
        style.headingSpacing = headings.map(\.spacingBelow)
        style.code = textStyle(codeBlock.block)
        style.codeHeader = codeHeader(over: style.codeHeader)
        style.codeBlockPadding = codeBlock.block.padding(in: layoutDirection)
        style.codeBlockPadding.top += style.codeHeader?.height ?? 0
        style.codeBlockBackground = codeBlock.block.background(in: layoutDirection)
        style.codeBlockSpacing = codeBlock.block.spacingBelow
        style.mathBlock = InlineStyle(
            font: mathBlock.font.map(uiFont),
            color: mathBlock.foregroundColor.map { UIColor($0) }
        )
        style.mathBlockPadding = mathBlock.padding(in: layoutDirection)
        style.mathBlockBackground = mathBlock.background(in: layoutDirection)
        style.mathBlockSpacing = mathBlock.spacingBelow
        style.table = tableStyle()
        if let color = thematicBreak.foregroundColor {
            style.thematicBreakColor = UIColor(color)
        }
        style.thematicBreakPadding = thematicBreak.padding(in: layoutDirection)
        style.thematicBreakBackground = thematicBreak.background(in: layoutDirection)
        style.thematicBreakSpacing = thematicBreak.spacingBelow
        for (index, (bulleted, ordered)) in zip(bulletedLists, orderedLists).enumerated() {
            bulleted.apply(to: &style.lists[level: index + 1, isOrdered: false])
            ordered.apply(to: &style.lists[level: index + 1, isOrdered: true])
        }
        apply(blockQuote, to: &style)
        style.codeSpan = inlineStyle(.codeSpan, over: style.codeSpan)
        style.link = inlineStyle(.link, over: style.link)
        style.inlineMath = inlineStyle(.math, over: style.inlineMath)
        if let blockSpacing {
            style.blockSpacing = blockSpacing
        }
        return style
    }

    /// Returns the look of the row at the top of code blocks.
    ///
    /// - Parameter standard: The look that applies where the code block style sets nothing.
    /// - Returns: The look, or `nil` if the style hides the row.
    private func codeHeader(over standard: CodeHeaderStyle?) -> CodeHeaderStyle? {
        guard codeBlock.headerVisibility != .hidden, var header = standard else {
            return nil
        }
        if let font = codeBlock.headerFont {
            header.font = uiFont(font)
        }
        if let color = codeBlock.headerForegroundColor {
            header.color = UIColor(color)
        }
        if let border = codeBlock.headerBorder {
            header.border =
                border.width > 0
                ? CodeHeaderStyle.Border(
                    color: UIColor(border.color),
                    width: border.width
                ) : nil
        }
        header.isRightToLeft = layoutDirection == .rightToLeft
        return header
    }

    /// Returns the look of tables, whose text takes what the table style leaves open from the text
    /// around the table.
    ///
    /// The least padding is the width of the border rounded up to whole points. The text of each
    /// column starts at a whole point, so less padding could put a line over the text or two lines
    /// around an empty column in the same place.
    private func tableStyle() -> TableStyle {
        let leastPadding = table.borderWidth.rounded(.up)
        let leading = max(table.cellLeadingPadding, leastPadding)
        let trailing = max(table.cellTrailingPadding, leastPadding)
        let isLeftToRight = layoutDirection == .leftToRight
        var style = TableStyle(
            cellPadding: BlockPadding(
                top: max(table.cellTopPadding, leastPadding),
                left: isLeftToRight ? leading : trailing,
                bottom: max(table.cellBottomPadding, leastPadding),
                right: isLeftToRight ? trailing : leading
            ),
            card: BlockBackground(
                color: UIColor(table.backgroundColor),
                cornerRadius: table.cornerRadius,
                borderColor: UIColor(table.borderColor),
                borderWidth: table.borderWidth
            ),
            headerBackground: UIColor(table.headerBackgroundColor)
        )
        style.spacingBelow = table.spacingBelow
        style.font = table.font.map(uiFont)
        style.color = table.foregroundColor.map { UIColor($0) }
        style.lineHeight = table.lineHeight.map(LineHeightRule.init)
        style.headerFont = table.headerFont.map(uiFont)
        style.headerColor = table.headerForegroundColor.map { UIColor($0) }
        return style
    }

    /// Sets the look of quotes in a layout style.
    private func apply(_ quote: MarkdownBlockQuote, to style: inout LayoutStyle) {
        style.quoteFont = quote.font.map(uiFont)
        if let color = quote.foregroundColor {
            style.quoteTextColor = UIColor(color)
        }
        style.quoteLineHeight = quote.lineHeight.map(LineHeightRule.init)
        if let width = quote.indentationWidth {
            style.quoteIndent = width
        }
        if let border = quote.leadingBorder {
            style.quoteRuleColor = UIColor(border.color)
            style.quoteRuleWidth = border.width
        }
        style.quoteParagraphSpacing = quote.paragraphSpacing
    }

    /// Returns the font that a SwiftUI font gives here, or the system font in place of one that
    /// ``CoreFontState/canDraw(_:)`` rules out.
    private func uiFont(_ font: Font) -> UIFont {
        drawableFont(font.resolve(in: fontContext).ctFont as UIFont)
    }

    /// Returns a font, or the system font in place of one that ``CoreFontState/canDraw(_:)`` rules
    /// out.
    private func drawableFont(_ font: UIFont) -> UIFont {
        CoreFontState.canDraw(font as CTFont) ? font : LayoutStyle.systemFont(like: font)
    }

    private func inlineStyle(
        _ element: MarkdownInlineElement,
        over standard: InlineStyle
    ) -> InlineStyle {
        guard let attributes = textAttributes[element]?.swiftUI else {
            return standard
        }
        return InlineStyle(
            font: scaledFonts[element].map(drawableFont) ?? attributes.font.map(uiFont)
                ?? standard.font,
            color: attributes.foregroundColor.map { UIColor($0) } ?? standard.color,
            background: attributes.backgroundColor.map { UIColor($0) } ?? standard.background,
            isUnderlined: attributes.underlineStyle.map { _ in true } ?? standard.isUnderlined
        )
    }
}

/// A theme and its layout style, which the views with equal themes share.
///
/// Each new view needs a style in its first frame, and building one resolves every font of the
/// theme. The views of a conversation usually share a few themes, so a view takes the style that
/// another view with an equal theme has. A view can also show blocks that were laid out ahead only
/// in the same style. Only the views and the documents that were laid out ahead hold the style, so
/// it goes away with the last of them.
@MainActor
package final class SharedLayoutStyle {
    /// The theme that the style comes from.
    let theme: MarkdownTheme

    /// The layout style of ``theme``.
    let style: LayoutStyle

    private struct Reference {
        weak var style: SharedLayoutStyle?
    }

    /// The styles built so far that something still holds, and some that nothing holds any more.
    private static var references: [Reference] = []

    private init(theme: MarkdownTheme) {
        self.theme = theme
        style = theme.layoutStyle()
    }

    /// Returns the shared style of a theme.
    ///
    /// - Parameter theme: The theme of the view.
    /// - Returns: The style of an equal theme if something holds one, and otherwise a new style.
    static func of(_ theme: MarkdownTheme) -> SharedLayoutStyle {
        for reference in references {
            if let style = reference.style, style.theme == theme {
                return style
            }
        }
        references.removeAll { $0.style == nil }
        let shared = SharedLayoutStyle(theme: theme)
        references.append(Reference(style: shared))
        return shared
    }
}

extension MarkdownBlock {
    init(font: Font) {
        self.font = font
    }

    /// Returns the padding with its leading and trailing space on the sides that a layout
    /// direction gives them.
    func padding(in direction: LayoutDirection) -> BlockPadding {
        let isLeftToRight = direction == .leftToRight
        return BlockPadding(
            top: topPadding,
            left: isLeftToRight ? leadingPadding : trailingPadding,
            bottom: bottomPadding,
            right: isLeftToRight ? trailingPadding : leadingPadding
        )
    }

    /// Returns the box behind the text and the padding, with the leading and trailing lines of its
    /// border on the sides that a layout direction gives them, or `nil` for a block that draws no
    /// box.
    func background(in direction: LayoutDirection) -> BlockBackground? {
        let hasBorder = borderWidth > 0 && !borderEdges.isEmpty
        let border = borderColor.flatMap { hasBorder ? UIColor($0) : nil }
        guard backgroundColor != nil || border != nil else {
            return nil
        }
        return BlockBackground(
            color: backgroundColor.map { UIColor($0) } ?? .clear,
            cornerRadius: cornerRadius,
            borderColor: border ?? .clear,
            borderWidth: border == nil ? 0 : borderWidth,
            borderEdges: borderEdges(in: direction)
        )
    }

    private func borderEdges(in direction: LayoutDirection) -> UIRectEdge {
        let isLeftToRight = direction == .leftToRight
        return UIRectEdge(
            borderEdges.map { edge in
                switch edge {
                case .top: .top
                case .leading: isLeftToRight ? .left : .right
                case .bottom: .bottom
                case .trailing: isLeftToRight ? .right : .left
                }
            }
        )
    }
}
