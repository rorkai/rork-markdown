import CRorkMarkdown
package import SwiftUI
package import UIKit

/// The font, color and line height of a run of text.
package struct TextStyle: Equatable, Sendable {
    package var font: UIFont

    /// The color of the text, which may be dynamic.
    package var color: UIColor

    package var lineHeight: LineHeightRule

    /// Creates a text style.
    package init(font: UIFont, color: UIColor, lineHeight: LineHeightRule) {
        self.font = font
        self.color = color
        self.lineHeight = lineHeight
    }
}

/// What an inline element such as a link or a code span changes about the text around it.
///
/// A property that is `nil` keeps the value of the surrounding text.
package struct InlineStyle: Equatable, Sendable {
    package var font: UIFont?
    package var color: UIColor?
    package var background: UIColor?
    package var isUnderlined: Bool

    /// Creates an inline style.
    package init(
        font: UIFont? = nil,
        color: UIColor? = nil,
        background: UIColor? = nil,
        isUnderlined: Bool = false
    ) {
        self.font = font
        self.color = color
        self.background = background
        self.isUnderlined = isUnderlined
    }
}

/// The look of the box that marks a task in a list.
package struct TaskBoxStyle: Equatable, Sendable {
    /// The length of the box's side in points.
    package var side: CGFloat

    package var cornerRadius: CGFloat

    /// The color of the outline of an open task.
    package var borderColor: UIColor

    /// The color that fills the box of a done task.
    package var fillColor: UIColor

    /// The color of the check mark inside the box of a done task.
    package var checkColor: UIColor

    /// Creates a task box style.
    package init(
        side: CGFloat,
        cornerRadius: CGFloat,
        borderColor: UIColor,
        fillColor: UIColor,
        checkColor: UIColor
    ) {
        self.side = side
        self.cornerRadius = cornerRadius
        self.borderColor = borderColor
        self.fillColor = fillColor
        self.checkColor = checkColor
    }

    /// Returns where a box goes on the tab that holds it in a line.
    ///
    /// The box centers on half the x-height of the tab's font above the baseline, with its top
    /// on a whole point. It starts where the tab starts, or ends where the tab ends in a
    /// paragraph that runs right to left.
    ///
    /// - Parameters:
    ///   - tab: The left and right edges of the tab, in the block's coordinates.
    ///   - baseline: The line's baseline, in the block's coordinates.
    ///   - font: The tab's font, or `nil` to center the box half its side above the baseline.
    ///   - isRightToLeft: Whether the tab's paragraph runs right to left.
    /// - Returns: The box's frame, in the block's coordinates.
    package func frame(
        onTab tab: ClosedRange<CGFloat>,
        baseline: CGFloat,
        font: UIFont?,
        isRightToLeft: Bool
    ) -> CGRect {
        CGRect(
            x: isRightToLeft ? tab.upperBound - side : tab.lowerBound,
            y: (baseline - ascent(besideTextIn: font)).rounded(),
            width: side,
            height: side
        )
    }

    /// Returns how far a box reaches above the baseline, before its top moves to a whole point.
    ///
    /// - Parameter font: The font of the tab that holds the box, or `nil` for a box that stands on
    ///   the baseline.
    /// - Returns: The distance in points from the baseline up to the top of the box.
    func ascent(besideTextIn font: UIFont?) -> CGFloat {
        ((font?.xHeight ?? side) + side) / 2
    }

    /// Returns the rectangles that draw a box, which are its box and, if its task is done, its
    /// check mark.
    ///
    /// - Parameters:
    ///   - frame: The box's frame.
    ///   - isChecked: Whether the box's task is done.
    /// - Returns: The box, then the check mark of a done task.
    package func rectangles(in frame: CGRect, isChecked: Bool) -> [TextRectangle] {
        guard isChecked else {
            return [
                TextRectangle(
                    kind: .uncheckedTaskBox(cornerRadius: cornerRadius),
                    frame: frame,
                    color: borderColor
                )
            ]
        }
        return [
            TextRectangle(
                kind: .checkedTaskBox(cornerRadius: cornerRadius),
                frame: frame,
                color: fillColor
            ),
            TextRectangle(kind: .checkMark, frame: frame, color: checkColor),
        ]
    }
}

/// The space in points that a block keeps between its edges and its text.
///
/// The sides are those of the screen, because the view resolves its leading and trailing edges
/// with its layout direction before the layout.
package struct BlockPadding: Hashable, Sendable {
    package var top: CGFloat
    package var left: CGFloat
    package var bottom: CGFloat
    package var right: CGFloat

    /// No space around the text.
    package static let zero = BlockPadding(top: 0, bottom: 0)

    /// Creates a padding.
    package init(top: CGFloat, left: CGFloat = 0, bottom: CGFloat, right: CGFloat = 0) {
        self.top = top
        self.left = left
        self.bottom = bottom
        self.right = right
    }
}

/// The color, corners and border of the box that a block draws behind its text and its padding.
package struct BlockBackground: Equatable, Sendable {
    /// The color of the box, which may be dynamic.
    package var color: UIColor

    /// The radius in points of the box's corners.
    package var cornerRadius: CGFloat

    /// The color of the line along the box's edge, which may be dynamic.
    package var borderColor: UIColor

    /// The width in points of the line along the box's edge, where 0 draws none.
    package var borderWidth: CGFloat

    /// The edges of the box that have the line.
    package var borderEdges: UIRectEdge

    /// Creates a background.
    package init(
        color: UIColor,
        cornerRadius: CGFloat,
        borderColor: UIColor = .clear,
        borderWidth: CGFloat = 0,
        borderEdges: UIRectEdge = .all
    ) {
        self.color = color
        self.cornerRadius = cornerRadius
        self.borderColor = borderColor
        self.borderWidth = borderWidth
        self.borderEdges = borderEdges
    }

    /// Whether the line runs along every edge of the box, and so around its corners.
    var hasBorderOnEveryEdge: Bool {
        borderEdges.isSuperset(of: [.top, .left, .bottom, .right])
    }

    /// Returns the width in points of the line along an edge of the box, or 0 for an edge without
    /// one.
    func borderWidth(on edge: UIRectEdge) -> CGFloat {
        borderEdges.contains(edge) ? borderWidth : 0
    }

    /// Returns the background with a corner radius of at most half the width and half the height of
    /// a box, as in a rounded rectangle of SwiftUI.
    ///
    /// With a larger radius, Core Animation draws the sides of a short box with a point in the
    /// middle (iOS 27.2 simulator, 2026-12-24).
    ///
    /// - Parameter size: The size of the box in points.
    /// - Returns: The background to draw in the box.
    package func limitingCornerRadius(to size: CGSize) -> BlockBackground {
        var background = self
        background.cornerRadius = min(cornerRadius, size.width / 2, size.height / 2)
        return background
    }
}

/// The values that a style gives the blocks that the document stacks, by the kind of the block.
///
/// They are the blocks at the root of the document, and the code blocks and tables inside lists and
/// quotes.
struct BlockValues<Value: Sendable>: Sendable {
    /// The values of headings of levels 1 to 6, in that order.
    var headings: [Value]

    var codeBlock: Value

    /// The value of display formulas.
    var mathBlock: Value

    var table: Value
    var thematicBreak: Value

    /// The value of every other block, and of headings without a value of their own.
    var other: Value

    /// Returns the value of a block of a kind.
    ///
    /// The level is that of a heading, or `nil` for another kind of block. Levels outside 1 to 6
    /// take the nearest one.
    func value(kind: RecordKind?, headingLevel: Int?) -> Value {
        switch kind {
        case .heading where !headings.isEmpty:
            headings[min(max(headingLevel ?? 1, 1), headings.count) - 1]
        case .code: codeBlock
        case .math: mathBlock
        case .table: table
        case .thematicBreak: thematicBreak
        default: other
        }
    }
}

/// The look of a table.
package struct TableStyle: Equatable, Sendable {
    /// The font of the text, or `nil` for that of the text around the table.
    package var font: UIFont?

    /// The color of the text, or `nil` for that of the text around the table.
    package var color: UIColor?

    /// The line height of the text, or `nil` for that of the text around the table.
    package var lineHeight: LineHeightRule?

    /// The font of the header row, or `nil` for the bold face of the font of the other rows.
    package var headerFont: UIFont?

    /// The color of the text in the header row, or `nil` for the color of the other rows.
    package var headerColor: UIColor?

    /// The space between the edges of a cell and its text.
    package var cellPadding: BlockPadding

    /// The box around the table, whose border also draws the lines between rows and columns.
    package var card: BlockBackground

    /// The color behind the header row, which may be dynamic.
    package var headerBackground: UIColor

    /// The space in points below the table, or `nil` for ``LayoutStyle/blockSpacing``.
    package var spacingBelow: CGFloat?

    /// Creates the look of a table whose text is that of the text around it, with a bold header row.
    package init(cellPadding: BlockPadding, card: BlockBackground, headerBackground: UIColor) {
        self.cellPadding = cellPadding
        self.card = card
        self.headerBackground = headerBackground
    }
}

/// The look of the row at the top of a code block that shows the block's language and a button
/// that copies its code.
///
/// The row sits inside the top padding of the block, so ``LayoutStyle/codeBlockPadding`` includes
/// its ``height``. The name and the button's symbol lie in the middle of the row.
package struct CodeHeaderStyle: Equatable, Sendable {
    /// The line along the bottom of the row, between it and the code.
    package struct Border: Equatable, Sendable {
        /// The color of the line, which may be dynamic.
        package var color: UIColor

        /// The height of the line in points, or `nil` for one pixel.
        package var width: CGFloat?

        /// Creates the look of a line.
        package init(color: UIColor, width: CGFloat? = nil) {
            self.color = color
            self.width = width
        }
    }

    /// The font of the language's name, whose size the row and the button's symbol follow.
    package var font: UIFont

    /// The color of the language's name and of the copy button, which may be dynamic.
    package var color: UIColor

    /// The line at the bottom of the row, or `nil` for a row without one.
    ///
    /// It lies inside the row, so its width does not change the ``height``.
    package var border: Border?

    /// Whether the name sits at the right edge and the button at the left edge, as in a
    /// right-to-left layout.
    package var isRightToLeft = false

    /// The height in points of the row.
    package var height: CGFloat { measures.height }

    /// The distance in points from the top of the row to the baseline of the language's name.
    package var baseline: CGFloat { measures.baseline }

    /// The point size of the copy button's symbol, which is about 15 points wide next to a name of
    /// 13 points.
    package var symbolSize: CGFloat { measures.symbol_size }

    /// The measures in points that the core gives the row for its ``font``.
    var measures: RmdCodeHeader {
        var measures = RmdCodeHeader()
        _ = rmd_code_header_measure(font.pointSize, font.lineHeight, font.ascender, &measures)
        return measures
    }

    /// Creates the look of the row.
    ///
    /// - Parameters:
    ///   - font: The font of the language's name.
    ///   - color: The color of the name and of the button.
    ///   - border: The line at the bottom of the row, or `nil` for a row without one.
    package init(font: UIFont, color: UIColor, border: Border? = nil) {
        self.font = font
        self.color = color
        self.border = border
    }
}

/// The fonts, colors and spacing that blocks are laid out and drawn with.
///
/// Colors may be dynamic. A ``CoreBlockLayout`` resolves them with the traits it draws for, so a
/// change of appearance or contrast needs no new layout. A change of a font or a length does.
package struct LayoutStyle: Equatable, Sendable {
    /// The style of paragraphs, list items and quotes.
    package var body: TextStyle

    /// The styles of headings of levels 1 to 6, in that order.
    package var headings: [TextStyle]

    /// The style of code blocks, whose font also shows the source of a display formula that the
    /// core cannot typeset.
    package var code: TextStyle

    package var codeSpan: InlineStyle
    package var link: InlineStyle

    /// The style of inline formulas, which take only its color.
    ///
    /// The color applies in quotes and links too. Without one, a formula has the color of the text
    /// around it.
    package var inlineMath: InlineStyle

    /// The style of display formulas, which take only its font and its color.
    ///
    /// A formula is as large as text in the font. The color applies in quotes too. Without a font
    /// or a color, a formula takes that of the text around it.
    package var mathBlock: InlineStyle

    /// The space in points between two paragraphs inside one block, such as the items of a loose
    /// list, unless the style of the list or the quote sets its own.
    package var paragraphSpacing: CGFloat

    /// The space in points between two blocks of the document, which their padding adds to.
    package var blockSpacing: CGFloat

    /// The space in points below headings of levels 1 to 6, in that order, where `nil` keeps
    /// ``blockSpacing``.
    package var headingSpacing: [CGFloat?]

    /// The space in points below code blocks, or `nil` for ``blockSpacing``.
    package var codeBlockSpacing: CGFloat?

    /// The space in points below display formulas, or `nil` for ``blockSpacing``.
    package var mathBlockSpacing: CGFloat?

    /// The space in points below thematic breaks, or `nil` for ``blockSpacing``.
    package var thematicBreakSpacing: CGFloat?

    /// The padding of headings of levels 1 to 6, in that order.
    package var headingPadding: [BlockPadding]

    package var codeBlockPadding: BlockPadding
    package var mathBlockPadding: BlockPadding
    package var thematicBreakPadding: BlockPadding

    package var table: TableStyle

    /// The backgrounds of headings of levels 1 to 6, in that order, where `nil` draws none.
    package var headingBackgrounds: [BlockBackground?]

    package var codeBlockBackground: BlockBackground?
    package var mathBlockBackground: BlockBackground?
    package var thematicBreakBackground: BlockBackground?

    /// The row with the language and the copy button at the top of each code block, or `nil` for
    /// code blocks without one.
    package var codeHeader: CodeHeaderStyle?

    /// The distance in points between the tab stops of text that is not code.
    package var tabInterval: CGFloat

    /// The look of the lists at each level.
    package var lists: ListStyles

    /// How far in points each level of a quote moves its text from the leading edge.
    ///
    /// A quote moves its text at least as far as its rule is wide.
    package var quoteIndent: CGFloat

    /// The width in points of the rule along the leading edge of a quote.
    package var quoteRuleWidth: CGFloat

    package var quoteRuleColor: UIColor

    /// The height in points of the rule that draws a thematic break.
    package var thematicBreakHeight: CGFloat

    package var thematicBreakColor: UIColor

    /// The font of text inside a quote, or `nil` for the font of the text around the quote.
    package var quoteFont: UIFont?

    /// The color of text inside a quote.
    package var quoteTextColor: UIColor

    /// The line height of text inside a quote, or `nil` for that of the text around the quote.
    package var quoteLineHeight: LineHeightRule?

    /// The space in points between two blocks inside a quote, or `nil` for ``paragraphSpacing``.
    package var quoteParagraphSpacing: CGFloat?

    /// The Dynamic Type size of the text, which a renderer of images reads.
    package var dynamicTypeSize = DynamicTypeSize.large

    /// The faces that strong and emphasized text take in the style's fonts.
    package let faces = FontFaces()

    /// The fonts that formulas take beside text in the style's fonts.
    package let formulaFonts = FormulaFonts()

    /// Creates a layout style.
    package init(
        body: TextStyle,
        headings: [TextStyle],
        code: TextStyle,
        codeSpan: InlineStyle,
        link: InlineStyle,
        inlineMath: InlineStyle,
        mathBlock: InlineStyle,
        paragraphSpacing: CGFloat,
        blockSpacing: CGFloat,
        headingSpacing: [CGFloat?],
        codeBlockSpacing: CGFloat?,
        mathBlockSpacing: CGFloat?,
        thematicBreakSpacing: CGFloat?,
        headingPadding: [BlockPadding],
        codeBlockPadding: BlockPadding,
        mathBlockPadding: BlockPadding,
        thematicBreakPadding: BlockPadding,
        table: TableStyle,
        headingBackgrounds: [BlockBackground?],
        codeBlockBackground: BlockBackground?,
        mathBlockBackground: BlockBackground?,
        thematicBreakBackground: BlockBackground?,
        codeHeader: CodeHeaderStyle?,
        tabInterval: CGFloat,
        lists: ListStyles,
        quoteIndent: CGFloat,
        quoteRuleWidth: CGFloat,
        quoteRuleColor: UIColor,
        thematicBreakHeight: CGFloat,
        thematicBreakColor: UIColor,
        quoteTextColor: UIColor
    ) {
        self.body = body
        self.headings = headings
        self.code = code
        self.codeSpan = codeSpan
        self.link = link
        self.inlineMath = inlineMath
        self.mathBlock = mathBlock
        self.paragraphSpacing = paragraphSpacing
        self.blockSpacing = blockSpacing
        self.headingSpacing = headingSpacing
        self.codeBlockSpacing = codeBlockSpacing
        self.mathBlockSpacing = mathBlockSpacing
        self.thematicBreakSpacing = thematicBreakSpacing
        self.headingPadding = headingPadding
        self.codeBlockPadding = codeBlockPadding
        self.mathBlockPadding = mathBlockPadding
        self.thematicBreakPadding = thematicBreakPadding
        self.table = table
        self.headingBackgrounds = headingBackgrounds
        self.codeBlockBackground = codeBlockBackground
        self.mathBlockBackground = mathBlockBackground
        self.thematicBreakBackground = thematicBreakBackground
        self.codeHeader = codeHeader
        self.tabInterval = tabInterval
        self.lists = lists
        self.quoteIndent = quoteIndent
        self.quoteRuleWidth = quoteRuleWidth
        self.quoteRuleColor = quoteRuleColor
        self.thematicBreakHeight = thematicBreakHeight
        self.thematicBreakColor = thematicBreakColor
        self.quoteTextColor = quoteTextColor
    }

    /// Returns the rule that draws a thematic break, which spans its line between the break's
    /// insets.
    ///
    /// The top of the rule lies on a whole point. A list marker that reaches past the break's inset,
    /// as a wide one does in a narrow block, comes before the rule on the line and shortens it.
    ///
    /// - Parameters:
    ///   - thematicBreak: The break.
    ///   - ascent: The distance in points from the baseline up to the top of the rule, which puts
    ///     the rule halfway between the ascent and the descent of the break's font.
    ///   - character: The left and right edges of the character at the break's location.
    ///   - baseline: The height of the line's baseline in the block's coordinates.
    ///   - width: The width of the block in points.
    ///   - isRightToLeft: Whether the line's paragraph runs right to left.
    /// - Returns: The rule, in the block's coordinates.
    func rule(
        of thematicBreak: RmdThematicBreak,
        ascent: CGFloat,
        after character: ClosedRange<CGFloat>,
        baseline: CGFloat,
        width: CGFloat,
        isRightToLeft: Bool
    ) -> TextRectangle {
        let markerEnd = isRightToLeft ? width - character.lowerBound : character.upperBound
        let inset = max(thematicBreak.inset, markerEnd)
        let top = baseline - ascent
        let frame = CGRect(
            x: isRightToLeft ? thematicBreak.trailing_inset : inset,
            y: top.rounded(),
            width: max(0, width - inset - thematicBreak.trailing_inset),
            height: thematicBreakHeight
        )
        return TextRectangle(kind: .rule, frame: frame, color: thematicBreakColor)
    }

    /// Returns the style of a heading level, where levels outside 1 to 6 take the nearest one.
    func heading(level: Int) -> TextStyle {
        guard !headings.isEmpty else {
            return body
        }
        return headings[min(max(level, 1), headings.count) - 1]
    }

    /// How far in points a quote moves its text, which is at least as far as its rule is wide.
    var quoteTextIndent: CGFloat {
        max(quoteIndent, quoteRuleWidth)
    }

    /// The style of the text in the rows of a table below its header row.
    ///
    /// It is that of paragraphs where the style of the table sets nothing. ``quotingTables()``
    /// returns the style for a table inside a quote.
    var tableText: TextStyle {
        TextStyle(
            font: table.font ?? body.font,
            color: table.color ?? body.color,
            lineHeight: table.lineHeight ?? body.lineHeight
        )
    }

    /// Returns the style of the text inside a quote.
    ///
    /// - Parameter text: The style of the text around the quote.
    /// - Returns: The color of quotes, with the font and the line height of the text around the
    ///   quote where the style of quotes sets none.
    func quotedText(in text: TextStyle) -> TextStyle {
        TextStyle(
            font: quoteFont ?? text.font,
            color: quoteTextColor,
            lineHeight: quoteLineHeight ?? text.lineHeight
        )
    }

    /// Returns the style with a system font of the same size in place of each font of the text.
    ///
    /// A system font is bold or monospaced where the font that it replaces is.
    func withSystemFonts() -> LayoutStyle {
        var style = self
        style.body.font = Self.systemFont(like: body.font)
        for index in headings.indices {
            style.headings[index].font = Self.systemFont(like: headings[index].font)
        }
        style.code.font = Self.systemFont(like: code.font)
        style.codeSpan.font = codeSpan.font.map(Self.systemFont)
        style.link.font = link.font.map(Self.systemFont)
        style.mathBlock.font = mathBlock.font.map(Self.systemFont)
        style.table.font = table.font.map(Self.systemFont)
        style.table.headerFont = table.headerFont.map(Self.systemFont)
        style.quoteFont = quoteFont.map(Self.systemFont)
        return style
    }

    /// Returns the system font that stands in for a font, which has 17 points if the font has no
    /// usual size.
    static func systemFont(like font: UIFont) -> UIFont {
        let traits = font.fontDescriptor.symbolicTraits
        let weight: UIFont.Weight = traits.contains(.traitBold) ? .bold : .regular
        let fontSize = CTFontGetSize(font as CTFont)
        let size = fontSize > 0 && fontSize < 1_000 ? fontSize : UIFont.labelFontSize
        return traits.contains(.traitMonoSpace)
            ? .monospacedSystemFont(ofSize: size, weight: weight)
            : .systemFont(ofSize: size, weight: weight)
    }

    /// Returns the style for a table inside a quote, whose text looks like that of the quote where
    /// the style of the table sets nothing.
    func quotingTables() -> LayoutStyle {
        let quote = quotedText(in: body)
        var style = self
        style.table.font = table.font ?? quote.font
        style.table.color = table.color ?? quote.color
        style.table.lineHeight = table.lineHeight ?? quote.lineHeight
        return style
    }

    /// The style of the empty line that holds the rule of a thematic break at the root of the
    /// document.
    ///
    /// The line is as tall as the rule, so that the padding of the break is all the space around
    /// the rule. The font is half that tall, because a line is never shorter than its font.
    var thematicBreakLine: TextStyle {
        TextStyle(
            font: .systemFont(ofSize: thematicBreakHeight / 2),
            color: body.color,
            lineHeight: .exact(points: thematicBreakHeight)
        )
    }

    /// The padding of the blocks that the document stacks, which headings, code blocks, display
    /// formulas and thematic breaks have.
    var blockPadding: BlockValues<BlockPadding> {
        BlockValues(
            headings: headingPadding,
            codeBlock: codeBlockPadding,
            mathBlock: mathBlockPadding,
            table: .zero,
            thematicBreak: thematicBreakPadding,
            other: .zero
        )
    }

    /// The space in points below the blocks that the document stacks.
    var spacingBelow: BlockValues<CGFloat> {
        BlockValues(
            headings: headingSpacing.map { $0 ?? blockSpacing },
            codeBlock: codeBlockSpacing ?? blockSpacing,
            mathBlock: mathBlockSpacing ?? blockSpacing,
            table: table.spacingBelow ?? blockSpacing,
            thematicBreak: thematicBreakSpacing ?? blockSpacing,
            other: blockSpacing
        )
    }

    /// The backgrounds of the blocks that the document stacks, where `nil` draws none.
    ///
    /// Headings, code blocks, display formulas and thematic breaks can have one.
    var blockBackground: BlockValues<BlockBackground?> {
        BlockValues(
            headings: headingBackgrounds,
            codeBlock: codeBlockBackground,
            mathBlock: mathBlockBackground,
            table: nil,
            thematicBreak: thematicBreakBackground,
            other: nil
        )
    }

    /// Returns the system's text styles at the content size of a trait collection, in the
    /// system's dynamic colors.
    ///
    /// Code blocks sit on a card with a row at its top that shows the language and a copy button.
    /// The card and the code have colors of their own for light and
    /// dark appearance.
    ///
    /// Lengths grow with the text size. Indents stop at twice their default length, so that a
    /// nested list keeps room for its text at the largest sizes.
    ///
    /// With Bold Text on, every font is heavier, as ``weight(_:for:)`` describes. Strong text
    /// stays heavier than the text around it, as ``FontFaces/face(of:isBold:isItalic:)``
    /// describes, except in the headings that are already black, the heaviest weight.
    package static func standard(for traits: UITraitCollection) -> LayoutStyle {
        func font(_ style: UIFont.TextStyle, weight: UIFont.Weight = .regular) -> UIFont {
            let base = UIFont.preferredFont(forTextStyle: style, compatibleWith: traits)
            guard weight != .regular else {
                return base
            }
            let descriptor = base.fontDescriptor.addingAttributes([
                .traits: [UIFontDescriptor.TraitKey.weight: Self.weight(weight, for: traits)]
            ])
            return UIFont(descriptor: descriptor, size: base.pointSize)
        }
        func monospaced(_ style: UIFont.TextStyle) -> UIFont {
            let size = UIFont.preferredFont(forTextStyle: style, compatibleWith: traits).pointSize
            return UIFont.monospacedSystemFont(
                ofSize: size,
                weight: Self.weight(.regular, for: traits)
            )
        }
        let label = UIColor.label
        let bodyMetrics = UIFontMetrics(forTextStyle: .body)
        func scaled(_ value: CGFloat) -> CGFloat {
            bodyMetrics.scaledValue(for: value, compatibleWith: traits)
        }
        func indent(_ value: CGFloat) -> CGFloat {
            min(scaled(value), value * 2)
        }
        let headingStyles: [(UIFont.TextStyle, UIFont.Weight)] = [
            (.title1, .bold), (.title2, .bold), (.title3, .semibold),
            (.headline, .semibold), (.subheadline, .semibold), (.footnote, .semibold),
        ]
        let codeFont = Self.codeFont(for: traits)
        let codeHeader = CodeHeaderStyle(
            font: font(.footnote, weight: .medium),
            color: Self.codeHeaderColor,
            border: CodeHeaderStyle.Border(color: .separator)
        )
        var codeBlockPadding = Self.codeBlockInsets
        codeBlockPadding.top += codeHeader.height
        var style = LayoutStyle(
            body: TextStyle(font: font(.body), color: label, lineHeight: .natural),
            headings: headingStyles.map { style, weight in
                TextStyle(font: font(style, weight: weight), color: label, lineHeight: .natural)
            },
            code: TextStyle(
                font: codeFont,
                color: Self.codeTextColor,
                lineHeight: .exact(points: Self.codeLineDistance(for: codeFont))
            ),
            codeSpan: InlineStyle(
                font: monospaced(.callout),
                background: .secondarySystemFill
            ),
            link: InlineStyle(color: .link, isUnderlined: false),
            inlineMath: InlineStyle(),
            mathBlock: InlineStyle(),
            paragraphSpacing: scaled(8),
            blockSpacing: scaled(8),
            headingSpacing: Array(repeating: nil, count: headingStyles.count),
            codeBlockSpacing: nil,
            mathBlockSpacing: nil,
            thematicBreakSpacing: nil,
            headingPadding: Array(repeating: .zero, count: headingStyles.count),
            codeBlockPadding: codeBlockPadding,
            mathBlockPadding: Self.mathBlockInsets,
            thematicBreakPadding: Self.thematicBreakInsets(for: traits),
            table: Self.standardTable,
            headingBackgrounds: Array(repeating: nil, count: headingStyles.count),
            codeBlockBackground: Self.codeBlockCard,
            mathBlockBackground: nil,
            thematicBreakBackground: nil,
            codeHeader: codeHeader,
            tabInterval: indent(22),
            lists: ListStyles(
                repeating: ListLevelStyle(
                    markerSpacing: scaled(6),
                    markerColor: .secondaryLabel,
                    taskBox: TaskBoxStyle(
                        side: scaled(15),
                        cornerRadius: scaled(4),
                        borderColor: .secondaryLabel,
                        fillColor: .label,
                        checkColor: .systemBackground
                    )
                )
            ),
            quoteIndent: indent(14),
            quoteRuleWidth: 3,
            quoteRuleColor: .separator,
            thematicBreakHeight: 1,
            thematicBreakColor: Self.standardThematicBreakColor,
            quoteTextColor: .secondaryLabel
        )
        style.dynamicTypeSize = DynamicTypeSize(traits.preferredContentSizeCategory) ?? .large
        return style
    }
}

extension LayoutStyle {
    /// The weights of the system font from the lightest to the heaviest.
    static let weights: [UIFont.Weight] = [
        .ultraLight, .thin, .light, .regular, .medium, .semibold, .bold, .heavy, .black,
    ]

    /// Returns the weight that text of a weight takes under the legibility weight of a trait
    /// collection.
    ///
    /// With Bold Text on, the weight is two steps heavier on the scale from ultralight to black,
    /// and black at most. The system's text styles and SwiftUI's fonts turn heavier the same way on
    /// iOS 26.5, where regular turns semibold, semibold turns heavy and bold turns black
    /// (2026-12-14). A weight between two steps counts as the heavier one.
    ///
    /// - Parameters:
    ///   - weight: The weight of the text with Bold Text off.
    ///   - traits: The traits whose legibility weight decides.
    /// - Returns: The weight to draw the text in.
    package static func weight(_ weight: UIFont.Weight, for traits: UITraitCollection)
        -> UIFont.Weight
    {
        guard traits.legibilityWeight == .bold else {
            return weight
        }
        let step = weights.firstIndex { $0.rawValue >= weight.rawValue } ?? weights.count - 1
        return weights[min(step + 2, weights.count - 1)]
    }

    /// Returns the font of code blocks, the system's monospaced font at 15 points scaled with
    /// the body text.
    ///
    /// With Bold Text on, the font is semibold, as ``weight(_:for:)`` describes.
    ///
    /// - Parameter traits: The traits whose content size and legibility weight the font follows.
    /// - Returns: The font at the content size of `traits`.
    package static func codeFont(for traits: UITraitCollection) -> UIFont {
        let size = UIFontMetrics(forTextStyle: .body).scaledValue(for: 15, compatibleWith: traits)
        return UIFont.monospacedSystemFont(ofSize: size, weight: weight(.regular, for: traits))
    }

    /// Returns the distance between the baselines of code.
    ///
    /// The distance is 2 points more than the font's natural line height.
    ///
    /// - Parameter font: The font of the code.
    /// - Returns: The distance in points.
    package static func codeLineDistance(for font: UIFont) -> CGFloat {
        font.lineHeight + max(0, font.leading) + 2
    }

    /// The color of the text of code blocks.
    package static let codeTextColor = UIColor(
        light: 0x111114,
        dark: 0xF7F7F9,
        increasedContrast: .label
    )

    /// The color of the language and the copy button at the top of code blocks.
    package static let codeHeaderColor = UIColor(
        light: 0x6C6C70,
        dark: 0xB9B9BE,
        increasedContrast: .label
    )

    /// The space in points between the edges of a code block and its code, before the row at its
    /// top.
    package static let codeBlockInsets = BlockPadding(top: 12, left: 16, bottom: 12, right: 16)

    /// The space in points between the edges of a display formula's block and the formula.
    package static let mathBlockInsets = BlockPadding(top: 4, bottom: 4)

    /// The color of the rule that draws a thematic break.
    package static let standardThematicBreakColor = UIColor.separator

    /// Returns the space between the edges of a thematic break and its rule, which is about the
    /// space that a line of the body text would have around the rule.
    ///
    /// - Parameter traits: The traits whose content size the space follows.
    /// - Returns: The space, which is 10 points above and below at the standard size.
    package static func thematicBreakInsets(for traits: UITraitCollection) -> BlockPadding {
        let inset = UIFontMetrics(forTextStyle: .body).scaledValue(for: 10, compatibleWith: traits)
        return BlockPadding(top: inset, bottom: inset)
    }

    /// The card that code blocks draw behind their code.
    package static let codeBlockCard = BlockBackground(
        color: UIColor(light: 0xF7F7F8, dark: 0x1E1F20),
        cornerRadius: 24,
        borderColor: UIColor(light: 0xE4E4E7, dark: 0x323335, increasedContrast: .systemGray),
        borderWidth: 1
    )

    /// The look of tables, whose text is that of paragraphs.
    static let standardTable = TableStyle(
        cellPadding: BlockPadding(top: 8, left: 12, bottom: 8, right: 12),
        card: BlockBackground(
            color: .clear,
            cornerRadius: 12,
            borderColor: codeBlockCard.borderColor,
            borderWidth: codeBlockCard.borderWidth
        ),
        headerBackground: .quaternarySystemFill
    )
}

extension UIColor {
    /// Creates a color that takes one of two RGB values by the appearance it resolves in.
    ///
    /// - Parameters:
    ///   - light: The color in light appearance, as `0xRRGGBB`.
    ///   - dark: The color in dark appearance, as `0xRRGGBB`.
    ///   - increasedContrast: The color to resolve instead when Increase Contrast is on, or `nil`
    ///     to keep the two values.
    convenience init(light: UInt32, dark: UInt32, increasedContrast: UIColor? = nil) {
        func color(_ value: UInt32) -> UIColor {
            UIColor(
                red: CGFloat((value >> 16) & 0xFF) / 255,
                green: CGFloat((value >> 8) & 0xFF) / 255,
                blue: CGFloat(value & 0xFF) / 255,
                alpha: 1
            )
        }
        let lightColor = color(light)
        let darkColor = color(dark)
        self.init { traits in
            if let increasedContrast, traits.accessibilityContrast == .high {
                return increasedContrast.resolvedColor(with: traits)
            }
            return traits.userInterfaceStyle == .dark ? darkColor : lightColor
        }
    }
}
