package import UIKit

/// The font, colour and line height of a run of text.
package struct TextStyle: Sendable {
    package var font: UIFont

    /// The colour of the text, which may be dynamic.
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
package struct InlineStyle: Sendable {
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
package struct TaskBoxStyle: Sendable {
    /// The length of the box's side in points.
    package var side: CGFloat

    package var cornerRadius: CGFloat

    /// The colour of the outline of an open task.
    package var borderColor: UIColor

    /// The colour that fills the box of a done task.
    package var fillColor: UIColor

    /// The colour of the check mark inside the box of a done task.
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

/// The color and corners of the box that a block draws behind its text and its padding.
package struct BlockBackground: Equatable, Sendable {
    /// The color of the box, which may be dynamic.
    package var color: UIColor

    /// The radius in points of the box's corners.
    package var cornerRadius: CGFloat

    /// Creates a background.
    package init(color: UIColor, cornerRadius: CGFloat) {
        self.color = color
        self.cornerRadius = cornerRadius
    }
}

/// The fonts, colours and spacing that blocks are laid out and drawn with.
///
/// Colours may be dynamic. A ``BlockLayout`` resolves them with the traits it draws for, so a
/// change of appearance or contrast needs no new layout. A change of a font or a length does.
package struct LayoutStyle: Sendable {
    /// The style of paragraphs, list items and quotes.
    package var body: TextStyle

    /// The styles of headings of levels 1 to 6, in that order.
    package var headings: [TextStyle]

    /// The style of code blocks, and of math until it gets a layout of its own.
    package var code: TextStyle

    package var codeSpan: InlineStyle
    package var link: InlineStyle

    /// The space in points between two paragraphs inside one block, such as the items of a loose
    /// list.
    package var paragraphSpacing: CGFloat

    /// The space in points between two blocks of the reply, which their padding adds to.
    package var blockSpacing: CGFloat

    /// The padding of headings of levels 1 to 6, in that order.
    package var headingPadding: [BlockPadding]

    package var codeBlockPadding: BlockPadding

    /// The backgrounds of headings of levels 1 to 6, in that order, where `nil` draws none.
    package var headingBackgrounds: [BlockBackground?]

    package var codeBlockBackground: BlockBackground?

    /// How far in points each level of a list moves its text from the leading edge.
    ///
    /// An ordered list moves its text further when its widest number needs the room.
    package var listIndent: CGFloat

    /// The smallest space in points between a list number and the text of its item.
    package var markerSpacing: CGFloat

    /// The colour of list bullets and numbers.
    package var markerColor: UIColor

    package var taskBox: TaskBoxStyle

    /// How far in points each level of a quote moves its text from the leading edge.
    package var quoteIndent: CGFloat

    /// The width in points of the rule along the leading edge of a quote.
    package var quoteRuleWidth: CGFloat

    package var quoteRuleColor: UIColor

    /// The colour of text inside a quote.
    package var quoteTextColor: UIColor

    /// Creates a layout style.
    package init(
        body: TextStyle,
        headings: [TextStyle],
        code: TextStyle,
        codeSpan: InlineStyle,
        link: InlineStyle,
        paragraphSpacing: CGFloat,
        blockSpacing: CGFloat,
        headingPadding: [BlockPadding],
        codeBlockPadding: BlockPadding,
        headingBackgrounds: [BlockBackground?],
        codeBlockBackground: BlockBackground?,
        listIndent: CGFloat,
        markerSpacing: CGFloat,
        markerColor: UIColor,
        taskBox: TaskBoxStyle,
        quoteIndent: CGFloat,
        quoteRuleWidth: CGFloat,
        quoteRuleColor: UIColor,
        quoteTextColor: UIColor
    ) {
        self.body = body
        self.headings = headings
        self.code = code
        self.codeSpan = codeSpan
        self.link = link
        self.paragraphSpacing = paragraphSpacing
        self.blockSpacing = blockSpacing
        self.headingPadding = headingPadding
        self.codeBlockPadding = codeBlockPadding
        self.headingBackgrounds = headingBackgrounds
        self.codeBlockBackground = codeBlockBackground
        self.listIndent = listIndent
        self.markerSpacing = markerSpacing
        self.markerColor = markerColor
        self.taskBox = taskBox
        self.quoteIndent = quoteIndent
        self.quoteRuleWidth = quoteRuleWidth
        self.quoteRuleColor = quoteRuleColor
        self.quoteTextColor = quoteTextColor
    }

    /// Returns the style of a heading level, where levels outside 1 to 6 take the nearest one.
    func heading(level: Int) -> TextStyle {
        guard !headings.isEmpty else {
            return body
        }
        return headings[min(max(level, 1), headings.count) - 1]
    }

    /// Returns the padding of a block, which only headings and code blocks have.
    func padding(of block: LayoutUnits) -> BlockPadding {
        padding(kind: block.rootKind, headingLevel: block.headingLevel)
    }

    /// Returns the padding of a block of a kind.
    ///
    /// Only headings and code blocks have padding.
    ///
    /// - Parameters:
    ///   - kind: The kind of the block's root record.
    ///   - headingLevel: The level of a heading, or `nil` for another kind of block.
    /// - Returns: The heading's padding for its level, the padding of code blocks, or no padding.
    func padding(kind: RecordKind?, headingLevel: Int?) -> BlockPadding {
        if let level = headingLevel, !headingPadding.isEmpty {
            return headingPadding[min(max(level, 1), headingPadding.count) - 1]
        }
        return kind == .code ? codeBlockPadding : .zero
    }

    /// Returns the background of a block, or `nil` for a block without one.
    ///
    /// Only headings and code blocks can have a background.
    func background(of block: LayoutUnits) -> BlockBackground? {
        if let level = block.headingLevel {
            guard !headingBackgrounds.isEmpty else {
                return nil
            }
            return headingBackgrounds[min(max(level, 1), headingBackgrounds.count) - 1]
        }
        return block.rootKind == .code ? codeBlockBackground : nil
    }

    /// Returns the system's text styles at the content size of a trait collection, in the
    /// system's dynamic colours.
    ///
    /// Lengths grow with the text size. Indents stop at twice their default length, so that a
    /// nested list keeps room for its text at the largest sizes.
    package static func standard(for traits: UITraitCollection) -> LayoutStyle {
        func font(_ style: UIFont.TextStyle, weight: UIFont.Weight = .regular) -> UIFont {
            let base = UIFont.preferredFont(forTextStyle: style, compatibleWith: traits)
            guard weight != .regular else {
                return base
            }
            let descriptor = base.fontDescriptor.addingAttributes([
                .traits: [UIFontDescriptor.TraitKey.weight: weight]
            ])
            return UIFont(descriptor: descriptor, size: base.pointSize)
        }
        func monospaced(_ style: UIFont.TextStyle) -> UIFont {
            let size = UIFont.preferredFont(forTextStyle: style, compatibleWith: traits).pointSize
            return UIFont.monospacedSystemFont(ofSize: size, weight: .regular)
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
        return LayoutStyle(
            body: TextStyle(font: font(.body), color: label, lineHeight: .natural),
            headings: headingStyles.map { style, weight in
                TextStyle(font: font(style, weight: weight), color: label, lineHeight: .natural)
            },
            code: TextStyle(font: monospaced(.footnote), color: label, lineHeight: .natural),
            codeSpan: InlineStyle(
                font: monospaced(.callout),
                background: .secondarySystemFill
            ),
            link: InlineStyle(color: .link, isUnderlined: false),
            paragraphSpacing: scaled(8),
            blockSpacing: scaled(8),
            headingPadding: Array(repeating: .zero, count: headingStyles.count),
            codeBlockPadding: .zero,
            headingBackgrounds: Array(repeating: nil, count: headingStyles.count),
            codeBlockBackground: nil,
            listIndent: indent(22),
            markerSpacing: scaled(6),
            markerColor: .secondaryLabel,
            taskBox: TaskBoxStyle(
                side: scaled(15),
                cornerRadius: scaled(4),
                borderColor: .secondaryLabel,
                fillColor: .label,
                checkColor: .systemBackground
            ),
            quoteIndent: indent(14),
            quoteRuleWidth: 3,
            quoteRuleColor: .separator,
            quoteTextColor: .secondaryLabel
        )
    }
}
