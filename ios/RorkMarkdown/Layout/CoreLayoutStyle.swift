import CRorkMarkdown
package import UIKit

/// A style with the core's copy of it, which every layout in the style shares.
///
/// The core names the fonts and the colors of the style by their indices here.
///
/// It is `Sendable`, with its pointer `nonisolated(unsafe)`, because the core never changes its
/// copy, and every call that reads it may run on any thread at the same time as others.
package final class CoreLayoutStyle: Sendable {
    /// The style.
    package let style: LayoutStyle

    /// The fonts by the numbers that the core has for them.
    let fonts: [UIFont]

    /// The colors by the numbers that the core has for them, where equal colors are one.
    let colors: [UIColor]

    /// The font of the line that holds a thematic break of its own.
    var thematicBreakFont: UIFont { fonts[2] }

    /// The core's copy.
    nonisolated(unsafe) let pointer: OpaquePointer

    /// Gives a style to the core.
    package init(_ style: LayoutStyle) {
        self.style = style
        let texts = [style.body, style.code, style.thematicBreakLine]
        fonts = texts.map(\.font)
        var colors = TextColors()
        let core = texts.enumerated().map { number, text in
            RmdTextStyle(text, font: UInt32(number), color: colors.number(of: text.color))
        }
        var values = RmdLayoutStyleValues(
            body: core[0],
            code: core[1],
            thematic_break: core[2],
            code_padding: RmdPadding(style.codeBlockPadding),
            formula_padding: RmdPadding(style.mathBlockPadding),
            thematic_break_padding: RmdPadding(style.thematicBreakPadding),
            code_tab_interval: BlockText.codeTabInterval(of: style.code.font),
            tab_interval: style.tabInterval,
            thematic_break_height: style.thematicBreakHeight,
            formula_color: style.mathBlock.color.map { colors.number(of: $0) } ?? RMD_NO_INDEX
        )
        self.colors = colors.colors
        var pointer: OpaquePointer?
        guard rmd_layout_style_create(&values, &pointer) == RMD_OK, let pointer else {
            preconditionFailure("The core refused the values of a style.")
        }
        self.pointer = pointer
    }

    deinit {
        var pointer: OpaquePointer? = pointer
        _ = rmd_layout_style_free(&pointer)
    }
}

/// Colors by the numbers that the core names them by, where equal colors have one number.
struct TextColors {
    private(set) var colors: [UIColor] = []
    private var numbers: [UIColor: UInt32] = [:]

    /// Starts with colors that differ from each other, whose numbers are their indices.
    init(_ colors: [UIColor] = []) {
        self.colors = colors
        for (number, color) in colors.enumerated() {
            numbers[color] = UInt32(number)
        }
    }

    /// Returns the number of a color, which is a new one unless an equal color has one.
    mutating func number(of color: UIColor) -> UInt32 {
        let next = UInt32(colors.count)
        let number = numbers[color, default: next]
        if number == next {
            colors.append(color)
            numbers[color] = number
        }
        return number
    }
}

extension RmdTextStyle {
    fileprivate init(_ text: TextStyle, font: UInt32, color: UInt32) {
        let (rule, value): (RmdLineHeightRule, CGFloat) =
            switch text.lineHeight {
            case .natural: (RMD_LINE_HEIGHT_NATURAL, 0)
            case let .exact(points): (RMD_LINE_HEIGHT_EXACT, points)
            case let .multiple(factor): (RMD_LINE_HEIGHT_MULTIPLE, factor)
            case let .leading(increase): (RMD_LINE_HEIGHT_LEADING, increase)
            }
        self.init(
            point_size: text.font.pointSize,
            line_height: value,
            line_height_rule: rule,
            font: font,
            color: color
        )
    }
}

extension RmdPadding {
    fileprivate init(_ padding: BlockPadding) {
        self.init(
            top: padding.top,
            left: padding.left,
            bottom: padding.bottom,
            right: padding.right
        )
    }
}
