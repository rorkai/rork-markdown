import CRorkMarkdown
import UIKit

/// A style with the core's copy of it, which every layout in the style shares.
///
/// The core names the fonts and the colors of the style by their indices here.
///
/// It is `Sendable`, with its pointer `nonisolated(unsafe)`, because the core never changes its
/// copy, and every call that reads it may run on any thread at the same time as others.
package final class CoreLayoutStyle: Sendable {
    /// The style.
    package let style: LayoutStyle

    /// The fonts by the numbers that the core has for them, where equal fonts are one.
    let fonts: [UIFont]

    /// The colors by the numbers that the core has for them, where equal colors are one.
    let colors: [UIColor]

    /// The core's copy.
    nonisolated(unsafe) let pointer: OpaquePointer

    /// Gives a style to the core.
    package init(_ style: LayoutStyle) {
        self.style = style
        var fonts = NumberedValues<SharedFont>()
        var colors = NumberedValues<UIColor>()
        func number(of font: UIFont?) -> UInt32 {
            fonts.number(of: font.map { SharedFont($0) })
        }
        func core(_ text: TextStyle) -> RmdTextStyle {
            RmdTextStyle(
                text,
                font: number(of: text.font),
                color: colors.number(of: text.color)
            )
        }
        let headings = (1...6).map { core(style.heading(level: $0)) }
        let headingPadding = (1...6).map { level in
            RmdPadding(style.blockPadding.value(kind: .heading, headingLevel: level))
        }
        func core(_ list: ListLevelStyle) -> RmdListStyle {
            RmdListStyle(
                indent: list.indent.map { max($0, 0) } ?? -1,
                marker_spacing: list.markerSpacing,
                paragraph_spacing: list.paragraphSpacing ?? style.paragraphSpacing,
                bullet_size: list.bulletSize.map { max($0, 0) } ?? -1,
                task_box_size: list.taskBox.side,
                number_color: colors.number(of: list.markerColor)
            )
        }
        let levels = 1...ListStyles.levelCount
        let bulletedLists = levels.map { core(style.lists[level: $0, isOrdered: false]) }
        let orderedLists = levels.map { core(style.lists[level: $0, isOrdered: true]) }
        var tableHeader = style.tableText
        tableHeader.color = style.table.headerColor ?? tableHeader.color
        tableHeader.font = style.table.headerFont ?? tableHeader.font
        var values = RmdLayoutStyleValues(
            body: core(style.body),
            code: core(style.code),
            thematic_break: core(style.thematicBreakLine),
            headings: Self.six(headings),
            table: core(style.tableText),
            table_header: core(tableHeader),
            quote: RmdQuoteStyle(
                text: core(style.quotedText(in: style.body)),
                indent: style.quoteTextIndent,
                paragraph_spacing: style.quoteParagraphSpacing ?? style.paragraphSpacing,
                rule_width: style.quoteRuleWidth
            ),
            bulleted_lists: Self.ten(bulletedLists),
            ordered_lists: Self.ten(orderedLists),
            heading_padding: Self.six(headingPadding),
            code_padding: RmdPadding(style.codeBlockPadding),
            code_line_width: CoreBlockLayout.maximumUnwrappedWidth,
            formula_padding: RmdPadding(style.mathBlockPadding),
            thematic_break_padding: RmdPadding(style.thematicBreakPadding),
            code_tab_interval: Self.codeTabInterval(of: style.code.font),
            tab_interval: style.tabInterval,
            thematic_break_height: style.thematicBreakHeight,
            hidden_color: colors.number(of: .clear),
            code_span_font: number(of: style.codeSpan.font),
            code_span_color: colors.number(of: style.codeSpan.color),
            code_span_background: colors.number(of: style.codeSpan.background),
            link_color: colors.number(of: style.link.color),
            inline_formula_color: colors.number(of: style.inlineMath.color),
            formula_font: number(of: style.mathBlock.font),
            formula_color: colors.number(of: style.mathBlock.color),
            is_link_underlined: style.link.isUnderlined,
            is_table_header_bold: style.table.headerFont == nil
        )
        self.fonts = fonts.values.map { $0.font as UIFont }
        self.colors = colors.values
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

    /// Returns the style with the fonts of the system, or this one for a text that keeps its style.
    func simplified(by simplification: CoreBlockLayout.Simplification) -> CoreLayoutStyle {
        simplification == .none ? self : CoreLayoutStyle(style.withSystemFonts())
    }

    /// Returns the values of the six levels of headings as a C array.
    private static func six<Value>(
        _ values: [Value]
    ) -> (Value, Value, Value, Value, Value, Value) {
        (values[0], values[1], values[2], values[3], values[4], values[5])
    }

    /// Returns the values of the ten levels of lists as a C array.
    private static func ten(_ lists: [RmdListStyle]) -> (
        RmdListStyle, RmdListStyle, RmdListStyle, RmdListStyle, RmdListStyle,
        RmdListStyle, RmdListStyle, RmdListStyle, RmdListStyle, RmdListStyle
    ) {
        (
            lists[0], lists[1], lists[2], lists[3], lists[4],
            lists[5], lists[6], lists[7], lists[8], lists[9]
        )
    }

    /// Returns the distance between the tab stops of a code block.
    ///
    /// The distance is the width of four spaces in the code's font.
    private static func codeTabInterval(of font: UIFont) -> CGFloat {
        var character: UniChar = 0x20
        var glyph = CGGlyph()
        guard CTFontGetGlyphsForCharacters(font as CTFont, &character, &glyph, 1) else {
            return font.pointSize * 2
        }
        let advance = CTFontGetAdvancesForGlyphs(font as CTFont, .horizontal, &glyph, nil, 1)
        return advance * 4
    }
}

/// Fonts or colors by the numbers that the core names them by, where equal ones have one number.
struct NumberedValues<Value: Hashable> {
    private(set) var values: [Value] = []
    private var numbers: [Value: UInt32] = [:]

    /// Starts with values that differ from each other, whose numbers are their indices.
    init(_ values: [Value] = []) {
        self.values = values
        for (number, value) in values.enumerated() {
            numbers[value] = UInt32(number)
        }
    }

    /// Returns the number of a value, which is a new one unless an equal value has one.
    mutating func number(of value: Value) -> UInt32 {
        let next = UInt32(values.count)
        let number = numbers[value, default: next]
        if number == next {
            values.append(value)
            numbers[value] = number
        }
        return number
    }

    /// Returns the number of a value that a style can leave out, or `RMD_NO_INDEX` without one.
    mutating func number(of value: Value?) -> UInt32 {
        guard let value else {
            return RMD_NO_INDEX
        }
        return number(of: value)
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
            x_height: text.font.xHeight,
            line_height: value,
            line_height_rule: rule,
            font: font,
            color: color
        )
    }
}

extension RmdPadding {
    init(_ padding: BlockPadding) {
        self.init(
            top: padding.top,
            left: padding.left,
            bottom: padding.bottom,
            right: padding.right
        )
    }
}
