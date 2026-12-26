import CRorkMarkdown
import UIKit

/// The text of a block as the core takes it, with its fonts, its look and what lies in it.
///
/// The core names colors and links by their indices here. Offsets count UTF-16 code units.
struct UnitText {
    /// A link and the range of its text.
    struct Link {
        var range: Range<Int>
        var destination: String
    }

    /// The code units of the text.
    let characters: [UInt16]

    /// The runs in the order of the text, which differ from their neighbors.
    private(set) var runs: [RmdTextRun] = []

    /// The styles of the paragraphs, each with the offset where the last paragraph in it ends.
    private(set) var paragraphStyles: [(style: NSParagraphStyle, end: Int)] = []

    /// The colors of the text and behind it, where equal colors are one.
    private(set) var colors: [UIColor] = []

    private(set) var links: [Link] = []
    private(set) var formulas: [RmdTextFormula] = []
    private(set) var formulaFonts: [RmdFormulaFonts] = []
    let attachments: [RmdTextAttachment]
    let shapes: [RmdTextShape]

    /// The space around the block that the indents of ``paragraphStyles`` hold.
    let padding: BlockPadding

    /// Whether the core replaces the characters that start outside ASCII.
    let isPlainText: Bool

    /// The indices of the fonts with the fonts themselves, so that no other font can take the
    /// identifier of one of them.
    private var fontIndices: [ObjectIdentifier: (font: UIFont, index: UInt16)] = [:]
    private var objectIndices: [ObjectIdentifier: UInt32] = [:]
    private var colorIndices: [UIColor: UInt32] = [:]
    private var lastDestination: AnyObject?

    /// Reads the text of a block in one pass over its attributes.
    ///
    /// - Parameters:
    ///   - blockText: The text.
    ///   - shapes: The shapes that the layout draws over characters, in the order of the text.
    ///   - sourceFormulas: The formulas that show their source without the core reading them, by
    ///     the offsets of their opening delimiters in the reply's source.
    ///   - simplification: What the block gives up of its look.
    ///   - fonts: The font state that the core lays out the text with.
    /// - Throws: ``CoreFontState/Failure`` if the core refuses a font.
    init(
        of blockText: BlockText,
        shapes: [RmdTextShape],
        sourceFormulas: Set<UInt32>,
        simplification: CoreBlockLayout.Simplification,
        fonts: CoreFontState
    ) throws(CoreFontState.Failure) {
        let string = blockText.string
        let length = string.length
        characters = [UInt16](unsafeUninitializedCapacity: length) { buffer, count in
            if let start = buffer.baseAddress {
                string.mutableString.getCharacters(
                    start,
                    range: NSRange(location: 0, length: length)
                )
            }
            count = length
        }
        attachments = blockText.attachments.map { attachment in
            RmdTextAttachment(
                offset: UInt32(attachment.location),
                identity: attachment.identity,
                width: Float(attachment.size.width),
                height: Float(attachment.size.height - attachment.depth),
                depth: Float(attachment.depth)
            )
        }
        self.shapes = shapes
        padding = blockText.padding
        isPlainText = simplification == .plainText
        let keys = Keys()
        var start = 0
        while start < length {
            var range = CFRange()
            let attributes = Attributes(
                dictionary: CFAttributedStringGetAttributes(string, start, &range)
            )
            let end = range.location + range.length
            let font = attributes.value(keys.font) as? UIFont ?? blockText.style.body.font
            add(attributes, font: try index(of: font, in: fonts), under: keys, in: start..<end)
            start = end
        }
        if !blockText.formulas.isEmpty {
            try addFormulas(
                blockText.formulas,
                style: simplification == .none ? blockText.style : nil,
                sourceFormulas: sourceFormulas,
                fonts: fonts
            )
        }
    }

    /// The keys of the attributes, which a lookup by `NSAttributedString.Key` would bridge each
    /// time.
    private struct Keys {
        let font = NSAttributedString.Key.font.rawValue as NSString
        let paragraphStyle = NSAttributedString.Key.paragraphStyle.rawValue as NSString
        let foregroundColor = NSAttributedString.Key.foregroundColor.rawValue as NSString
        let backgroundColor = NSAttributedString.Key.backgroundColor.rawValue as NSString
        let strikethrough = NSAttributedString.Key.strikethroughStyle.rawValue as NSString
        let underline = NSAttributedString.Key.underlineStyle.rawValue as NSString
        let link = NSAttributedString.Key.markdownLinkDestination.rawValue as NSString
    }

    /// The attributes of a stretch of text.
    private struct Attributes {
        var dictionary: CFDictionary?

        func value(_ key: NSString) -> AnyObject? {
            CFDictionaryGetValue(dictionary, Unmanaged.passUnretained(key).toOpaque()).map {
                Unmanaged<AnyObject>.fromOpaque($0).takeUnretainedValue()
            }
        }

        func isDrawn(_ key: NSString) -> Bool {
            (value(key) as? NSNumber)?.intValue ?? 0 != 0
        }
    }

    private mutating func add(
        _ attributes: Attributes,
        font: UInt16,
        under keys: Keys,
        in range: Range<Int>
    ) {
        let style = isPlainText ? nil : attributes.value(keys.paragraphStyle) as? NSParagraphStyle
        add(style ?? .default, endingAt: range.upperBound)
        let background = (attributes.value(keys.backgroundColor) as? UIColor).map { index(of: $0) }
        let run = RmdTextRun(
            end: UInt32(range.upperBound),
            color: index(of: attributes.value(keys.foregroundColor) as? UIColor ?? .black),
            background: background ?? RMD_NO_INDEX,
            link: linkIndex(of: attributes.value(keys.link), in: range),
            font: font,
            is_struck: attributes.isDrawn(keys.strikethrough),
            is_underlined: attributes.isDrawn(keys.underline)
        )
        if let last = runs.last, last.hasLook(of: run) {
            runs[runs.count - 1].end = run.end
        } else {
            runs.append(run)
        }
    }

    private mutating func add(_ style: NSParagraphStyle, endingAt end: Int) {
        if let last = paragraphStyles.last, last.style === style || last.style.isEqual(style) {
            paragraphStyles[paragraphStyles.count - 1].end = end
        } else {
            paragraphStyles.append((style, end))
        }
    }

    /// Adds the formulas of the block.
    ///
    /// - Parameters:
    ///   - spans: The formulas in the order of the text.
    ///   - style: The style that names the fonts of the formulas, or `nil` to show their source.
    ///   - sourceFormulas: The formulas that show their source, as the initializer takes them.
    ///   - fonts: The font state that the core lays out the text with.
    /// - Throws: ``CoreFontState/Failure`` if the core refuses a font.
    private mutating func addFormulas(
        _ spans: [FormulaSpan],
        style: LayoutStyle?,
        sourceFormulas: Set<UInt32>,
        fonts: CoreFontState
    ) throws(CoreFontState.Failure) {
        var lastFont: (font: UIFont, index: UInt32)?
        for span in spans {
            if let style, lastFont?.font !== span.font {
                lastFont = (span.font, RMD_NO_INDEX)
                if let faces = style.formulaFonts.faces(beside: span.font, of: style.faces) {
                    lastFont = (span.font, UInt32(formulaFonts.count))
                    formulaFonts.append(try indices(of: faces, in: fonts))
                }
            }
            formulas.append(
                RmdTextFormula(
                    start: UInt32(span.range.lowerBound),
                    end: UInt32(span.range.upperBound),
                    identity: span.identity,
                    fonts: lastFont?.index ?? RMD_NO_INDEX,
                    source_font: try sourceFontIndex(of: span, in: fonts),
                    is_closed: span.isClosed,
                    is_display: span.isDisplay,
                    shows_source: sourceFormulas.contains(span.identity)
                )
            )
        }
    }

    /// Returns the index of the font that the source of a formula takes.
    ///
    /// It is the font of the text around the formula when the core refuses that of code, because
    /// most formulas never show their source.
    private mutating func sourceFontIndex(
        of span: FormulaSpan,
        in fonts: CoreFontState
    ) throws(CoreFontState.Failure) -> UInt16 {
        do {
            return try index(of: span.sourceFont, in: fonts)
        } catch {
            return try index(of: span.font, in: fonts)
        }
    }

    private mutating func indices(
        of faces: FormulaFonts.Faces,
        in fonts: CoreFontState
    ) throws(CoreFontState.Failure) -> RmdFormulaFonts {
        RmdFormulaFonts(
            math: try index(of: faces.math, in: fonts),
            text: RmdTextFonts(
                regular: try index(of: faces.regular, in: fonts),
                bold: try index(of: faces.bold, in: fonts),
                italic: try index(of: faces.italic, in: fonts),
                bold_italic: try index(of: faces.boldItalic, in: fonts),
                sans_serif: try index(of: faces.sansSerif, in: fonts),
                monospace: try index(of: faces.monospaced, in: fonts)
            )
        )
    }

    private mutating func index(
        of font: UIFont,
        in fonts: CoreFontState
    ) throws(CoreFontState.Failure) -> UInt16 {
        let identifier = ObjectIdentifier(font)
        if let known = fontIndices[identifier] {
            return known.index
        }
        let index = try fonts.instance(of: font)
        fontIndices[identifier] = (font, index)
        return index
    }

    private mutating func index(of color: UIColor) -> UInt32 {
        let identifier = ObjectIdentifier(color)
        if let index = objectIndices[identifier] {
            return index
        }
        let next = UInt32(colors.count)
        let index = colorIndices[color, default: next]
        if index == next {
            colors.append(color)
            colorIndices[color] = index
        }
        objectIndices[identifier] = index
        return index
    }

    /// Returns the index of the link that some text belongs to, which is the last one when that
    /// ends where the text starts and leads to the same destination.
    ///
    /// Two spellings of one character, such as U+00E9 and an e with U+0301, are equal to `String`
    /// but lead to different addresses.
    private mutating func linkIndex(of value: AnyObject?, in range: Range<Int>) -> UInt32 {
        guard let value, let destination = value as? String else {
            return RMD_NO_INDEX
        }
        if let last = links.last, last.range.upperBound == range.lowerBound,
            value === lastDestination || last.destination.utf8.elementsEqual(destination.utf8)
        {
            links[links.count - 1].range = last.range.lowerBound..<range.upperBound
        } else {
            links.append(Link(range: range, destination: destination))
        }
        lastDestination = value
        return UInt32(links.count - 1)
    }
}

extension RmdTextRun {
    /// Returns whether the text of another run has the same font and the same look.
    fileprivate func hasLook(of other: RmdTextRun) -> Bool {
        font == other.font && color == other.color && background == other.background
            && link == other.link && is_struck == other.is_struck
            && is_underlined == other.is_underlined
    }
}
