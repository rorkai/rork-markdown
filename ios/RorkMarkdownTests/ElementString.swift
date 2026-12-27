import CRorkMarkdown
import UIKit

@testable import RorkMarkdown

/// The text that the core builds for an element, as an attributed string that Core Text and TextKit
/// 2 lay out.
struct ElementString {
    /// The text as the core gives it.
    let text: CoreAttributedText

    /// The characters with their fonts, colors, lines and paragraph styles.
    let string: NSMutableAttributedString

    /// Builds the text of an element.
    ///
    /// - Parameters:
    ///   - element: The element.
    ///   - style: The fonts, colors and spacing of the element.
    ///   - width: The width in points that the text wraps at.
    ///   - codeColors: The colors of the lines of a code block.
    ///   - firstCodeLine: The index in the whole code block of the element's first line.
    /// - Throws: ``CoreFontState/Failure`` if the core refuses a font.
    init(
        element: TextElement,
        style: LayoutStyle,
        width: CGFloat,
        codeColors: CodeColors = CodeColors(),
        firstCodeLine: Int = 0
    ) throws {
        let fonts = try CoreFontState()
        text = try fonts.attributedText(
            of: element.records,
            style: CoreLayoutStyle(style),
            width: width,
            wrappingWidth: width > 0 ? width : .infinity,
            codeColors: codeColors,
            firstCodeLine: firstCodeLine
        )
        string = NSMutableAttributedString(string: text.string)
        var start = 0
        for run in text.runs {
            let end = Int(run.end)
            string.addAttributes(
                Self.attributes(of: run, colors: text.colors, fonts: fonts),
                range: NSRange(start..<end)
            )
            start = end
        }
        start = 0
        for paragraphs in text.styledParagraphs {
            let end = Int(paragraphs.end)
            string.addAttribute(
                .paragraphStyle,
                value: Self.paragraphStyle(paragraphs.style),
                range: NSRange(start..<end)
            )
            start = end
        }
    }

    private static func attributes(
        of run: RmdTextRun,
        colors: [UIColor],
        fonts: CoreFontState
    ) -> [NSAttributedString.Key: Any] {
        var attributes: [NSAttributedString.Key: Any] = [
            .foregroundColor: colors[Int(run.color)]
        ]
        attributes[.font] = fonts.font(at: run.font)
        if run.background != RMD_NO_INDEX {
            attributes[.backgroundColor] = colors[Int(run.background)]
        }
        if run.is_struck {
            attributes[.strikethroughStyle] = NSUnderlineStyle.single.rawValue
        }
        if run.is_underlined {
            attributes[.underlineStyle] = NSUnderlineStyle.single.rawValue
        }
        return attributes
    }

    private static func paragraphStyle(_ style: RmdParagraphStyle) -> NSParagraphStyle {
        let paragraph = NSMutableParagraphStyle()
        paragraph.baseWritingDirection =
            switch style.direction {
            case RMD_WRITING_DIRECTION_LEFT_TO_RIGHT: .leftToRight
            case RMD_WRITING_DIRECTION_RIGHT_TO_LEFT: .rightToLeft
            default: .natural
            }
        paragraph.firstLineHeadIndent = style.first_line_head_indent
        paragraph.headIndent = style.head_indent
        paragraph.tailIndent = style.tail_indent
        paragraph.tabStops = UnsafeBufferPointer(
            start: style.tab_stops,
            count: style.tab_stop_count
        ).map { stop in
            NSTextTab(
                textAlignment: stop.alignment == RMD_TAB_ALIGNMENT_LEFT ? .left : .natural,
                location: stop.location
            )
        }
        paragraph.defaultTabInterval = style.default_tab_interval
        paragraph.minimumLineHeight = style.minimum_line_height
        paragraph.lineSpacing = style.line_spacing
        paragraph.paragraphSpacingBefore = style.paragraph_spacing_before
        paragraph.paragraphSpacing = style.paragraph_spacing
        return paragraph
    }

    /// Returns the style of a paragraph that runs right to left, with its indents and tab stops
    /// mirrored to the other side.
    ///
    /// The core measures the indents of a paragraph with natural direction from the left edge and
    /// moves them to the side where the paragraph starts. TextKit 2 keeps them on the left, even
    /// when the first strong character makes the paragraph run right to left, so it needs the
    /// direction and the mirrored indents. The padding of the element stays on its side. The tab
    /// stops of such a paragraph count from where each line starts, plus its tail indent. The
    /// markers sit on the first line, so each stop moves by where that line starts and by the tail
    /// indent.
    ///
    /// - Parameter paragraph: A style of ``string`` with natural direction.
    /// - Returns: A copy of the style that runs right to left.
    func rightToLeftStyle(of paragraph: NSParagraphStyle) -> NSParagraphStyle {
        guard let mirrored = paragraph.mutableCopy() as? NSMutableParagraphStyle else {
            return paragraph
        }
        let shift = text.contents.input.right_padding - text.contents.input.left_padding
        mirrored.baseWritingDirection = .rightToLeft
        mirrored.firstLineHeadIndent = paragraph.firstLineHeadIndent + shift
        mirrored.headIndent = paragraph.headIndent + shift
        mirrored.tailIndent = paragraph.tailIndent + shift
        mirrored.tabStops = paragraph.tabStops.map { stop in
            NSTextTab(
                textAlignment: stop.alignment,
                location: stop.location - paragraph.firstLineHeadIndent - mirrored.tailIndent,
                options: stop.options
            )
        }
        return mirrored
    }
}
