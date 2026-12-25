import Foundation
import RorkMarkdown
import Testing
import UIKit

/// A family that the comparison sets the body and the headings in.
///
/// Helvetica and Times show differences that the system font hides, because text in them falls
/// back to other fonts for the scripts they lack.
enum ComparedFamily: String, CaseIterable, Sendable {
    case system
    case helvetica
    case times

    /// Returns the standard style of a text size, with its body and headings in this family.
    func style(for size: TextSize) -> LayoutStyle {
        var style = size.style
        guard let (regular, bold) = names else {
            return style
        }
        style.body.font = UIFont(name: regular, size: style.body.font.pointSize) ?? style.body.font
        for index in style.headings.indices {
            let font = style.headings[index].font
            style.headings[index].font = UIFont(name: bold, size: font.pointSize) ?? font
        }
        return style
    }

    private var names: (regular: String, bold: String)? {
        switch self {
        case .system: nil
        case .helvetica: ("Helvetica", "Helvetica-Bold")
        case .times: ("TimesNewRomanPSMT", "TimesNewRomanPS-BoldMT")
        }
    }
}

/// Where the lines of one block differ between ``BlockLayout`` and ``CoreBlockLayout``.
struct LineDifferences {
    /// The lines whose text ranges differ, or the line counts when they differ.
    var ranges: [String] = []

    /// The lines whose tops or baselines differ by more than a hundredth of a point, and the
    /// block's height and advance when either differs by that much.
    var tops: [String] = []

    /// Whether both layouts end the first line whose text differs inside a word, and TextKit 2
    /// ends it earlier.
    var breaksEarlierInsideWord = false

    /// Whether the first line whose text differs holds one composed character sequence in TextKit 2
    /// that is wider than the line, and the core ends the line inside that sequence.
    var breaksInsideOverlongSequence = false

    /// Whether the core ends the first line whose text differs inside TextKit 2's line, whose text
    /// alone is wider than the line.
    var breaksInsideLineTooWideAlone = false

    /// Whether TextKit 2 ends the first line whose text differs right before or after a quotation
    /// mark between an ASCII letter and a Han character.
    var breaksAtLatinQuotationMark = false

    /// Whether every line matches and the bottom of the last line does too, and TextKit 2 rounds
    /// that bottom up to a height one point taller.
    var textKitRoundsHeightPastBottom = false
}

/// A known cause of differences between ``BlockLayout`` and ``CoreBlockLayout``, which the
/// comparison accepts until a change removes it.
///
/// The causes come from runs on the iOS 26.5 and 27.2 simulators on 2026-12-20 and 2026-12-21.
enum KnownDifference: String, CaseIterable, Sendable {
    /// TextKit 2 hyphenates a word wider than its line at a syllable and draws the hyphen, even
    /// with hyphenation off, while the core breaks the word between grapheme clusters. Issue #199
    /// records it.
    case overlongWord = "overlong word"

    /// ``BlockLayout`` raises the lines of a paragraph that holds a combining mark or a font that
    /// fallback picks until the ink of each line fits inside its box with half a point to spare.
    /// The core grows a line only where its ink would reach into the ink of the lines above, and
    /// plain TextKit 2 does neither.
    case inkRule = "ink rule"

    /// TextKit 2 keeps a composed character sequence of `NSString` on one line even if the line is
    /// too narrow for it, while the core ends such a line at the first opportunity inside the
    /// sequence (iOS 27.2 simulator, 2026-12-24). A sequence can hold a whole Burmese word.
    case overlongSequence = "overlong sequence"

    /// TextKit 2 measures a line with the kerning toward the character after it, even if that
    /// character starts the next line, while the core measures the line as it draws it. A Tibetan
    /// word can therefore fit only in TextKit 2 (iOS 27.2 simulator, 2026-12-25).
    case kerningAtLineEnd = "kerning at a line end"

    /// The layouts can end a line of Japanese text in Times at another character. Issue #94
    /// records it.
    case japaneseLineBreaks = "Japanese line breaks"

    /// TextKit 2 also ends lines right before or after some quotation marks that UAX #14 keeps with
    /// the text around them, because that text is not all East Asian. The preferred languages
    /// decide which marks those are, and Apple does not document the choice.
    case quotationMarks = "quotation marks"

    /// TextKit 2 sums line heights with a rounding error, so a block whose lines end on a whole
    /// point, such as 253, can end at 253.00000000000006 and round up to a height of 254.
    case roundedHeight = "rounded height"

    /// Scripts whose samples hold combining marks or characters that a font picked by fallback
    /// draws.
    private static let scriptsWithInkRule: Set<Substring> = [
        "tibetan", "persian", "arabic", "chinese", "mixed-direction", "emoji", "thai", "burmese",
        "words",
    ]

    /// Finds the cause of the differences in a block of a sample, or returns `nil` when no known
    /// cause explains them.
    ///
    /// A block whose line ranges differ counts under the cause of its first range difference,
    /// even where another cause moves some of its lines too.
    init?(sample: String, family: ComparedFamily, differences: LineDifferences) {
        let script = sample.prefix { $0 != " " }
        if !differences.ranges.isEmpty {
            if differences.breaksEarlierInsideWord {
                self = .overlongWord
            } else if differences.breaksInsideOverlongSequence {
                self = .overlongSequence
            } else if differences.breaksAtLatinQuotationMark {
                self = .quotationMarks
            } else if script == "japanese" {
                self = .japaneseLineBreaks
            } else if differences.breaksInsideLineTooWideAlone {
                self = .kerningAtLineEnd
            } else {
                return nil
            }
        } else if differences.textKitRoundsHeightPastBottom {
            self = .roundedHeight
        } else if sample.hasPrefix("stacked-marks") || sample == "code line with marks below"
            || Self.scriptsWithInkRule.contains(script)
            || (family == .helvetica && sample == "nested bullet list")
        {
            self = .inkRule
        } else {
            return nil
        }
    }
}

/// Compares the lines of one block in both layouts.
///
/// Each line's text is the text on the lines at its baseline, not on the lines across its whole
/// box. TextKit 2 can give a line a box whose bottom reaches past the top of the next line by a
/// rounding error, such as 2e-14 points in 17-point Helvetica on the iOS 27.2 simulator
/// (2026-12-20), and the text across that box would then hold both lines.
func lineDifferences(
    of block: PatchBlock,
    source: [UInt16],
    style: LayoutStyle,
    width: CGFloat,
    fonts: CoreFontState
) throws -> LineDifferences {
    let textKit = BlockLayout(block: block, source: SourceSpan(source), style: style, width: width)
    let core = try CoreBlockLayout(
        block: block,
        source: SourceSpan(source),
        style: style,
        width: width,
        fonts: fonts
    )
    var differences = LineDifferences()
    let expected = textKit.lines.map {
        textKit.textRange(onLinesIn: $0.baseline..<($0.baseline + 0.01))
    }
    let actual = core.lines.map { core.textRange(onLinesIn: $0.baseline..<($0.baseline + 0.01)) }
    if expected.count != actual.count {
        differences.ranges.append("\(actual.count) lines, TextKit \(expected.count)")
    }
    for (index, (range, textKitRange)) in zip(actual, expected).enumerated()
    where range != textKitRange {
        differences.ranges.append("line \(index) \(range), TextKit \(textKitRange)")
    }
    if let (index, (range, textKitRange)) = zip(actual, expected).enumerated()
        .first(where: { $0.element.0 != $0.element.1 })
    {
        let text = Array(textKit.text.utf16)
        differences.breaksEarlierInsideWord =
            textKitRange.upperBound < range.upperBound
            && isInsideWord(textKitRange.upperBound, of: text)
            && isInsideWord(range.upperBound, of: text)
        let sequence = (textKit.text as NSString).rangeOfComposedCharacterSequence(
            at: textKitRange.lowerBound
        )
        let clusters = GraphemeClusterBoundaries(of: textKit.text)
        let sequenceWidth = core.frames(of: [textKitRange]).joined().reduce(0) { $0 + $1.width }
        differences.breaksInsideOverlongSequence =
            Range(sequence) == textKitRange && textKitRange.contains(range.upperBound)
            && clusters.contains(range.upperBound)
            && sequenceWidth > width - textKit.lines[index].bounds.minX
        let string = BlockText(
            block: block,
            source: SourceSpan(source),
            style: style,
            width: width
        ).string
        let line = CTLineCreateWithAttributedString(
            string.attributedSubstring(from: NSRange(textKitRange))
        )
        let widthAlone =
            CTLineGetTypographicBounds(line, nil, nil, nil) - CTLineGetTrailingWhitespaceWidth(line)
        differences.breaksInsideLineTooWideAlone =
            textKitRange.contains(range.upperBound) && clusters.contains(range.upperBound)
            && widthAlone > width - textKit.lines[index].bounds.minX
        differences.breaksAtLatinQuotationMark = isBesideLatinQuotationMark(
            textKitRange.upperBound,
            of: text
        )
    }
    for (index, (line, textKitLine)) in zip(core.lines, textKit.lines).enumerated() {
        let top = line.bounds.minY
        let textKitTop = textKitLine.bounds.minY
        if abs(top - textKitTop) > 0.01 || abs(line.baseline - textKitLine.baseline) > 0.01 {
            differences.tops.append(
                "line \(index) top \(top) baseline \(line.baseline), TextKit \(textKitTop) "
                    + "\(textKitLine.baseline)"
            )
        }
    }
    let advanceMatches = abs(core.advance - textKit.advance) <= 0.01
    if abs(core.height - textKit.height) > 0.01 || !advanceMatches {
        let bottom = core.lines.last?.bounds.maxY ?? 0
        let textKitBottom = textKit.lines.last?.bounds.maxY ?? 0
        differences.textKitRoundsHeightPastBottom =
            differences.tops.isEmpty && advanceMatches && abs(bottom - textKitBottom) <= 0.01
            && textKit.height - core.height == 1
        differences.tops.append(
            "height \(core.height) advance \(core.advance), TextKit \(textKit.height) "
                + "\(textKit.advance)"
        )
    }
    return differences
}

/// Returns whether a UTF-16 offset of `text` lies between two code units of letters or marks.
private func isInsideWord(_ offset: Int, of text: [UInt16]) -> Bool {
    guard offset > 0, offset < text.count else {
        return false
    }
    return [text[offset - 1], text[offset]].allSatisfy { unit in
        guard let scalar = Unicode.Scalar(unit) else {
            return false
        }
        return CharacterSet.letters.contains(scalar)
            || CharacterSet.nonBaseCharacters.contains(scalar)
    }
}

/// Returns whether a UTF-16 offset of `text` lies right before or after a quotation mark that
/// stands between an ASCII letter and a Han character, in either order.
private func isBesideLatinQuotationMark(_ offset: Int, of text: [UInt16]) -> Bool {
    func scalar(at index: Int) -> Unicode.Scalar? {
        text.indices.contains(index) ? Unicode.Scalar(text[index]) : nil
    }
    func areLetterAndHan(_ first: Unicode.Scalar, _ second: Unicode.Scalar) -> Bool {
        first.isASCII && first.properties.isAlphabetic && second.properties.isIdeographic
    }
    return [offset - 1, offset].contains { mark in
        guard text.indices.contains(mark), "‘’“”".utf16.contains(text[mark]),
            let before = scalar(at: mark - 1), let after = scalar(at: mark + 1)
        else { return false }
        return areLetterAndHan(before, after) || areLetterAndHan(after, before)
    }
}

/// The width step that the floors in ``matchFloors`` hold for.
private let defaultWidthStep = 50

/// The distance in points between neighboring widths that the comparison lays samples out at,
/// from 200 to 500.
///
/// The step comes from the `CORE_LAYOUT_WIDTH_STEP` environment variable, 50 by default. A
/// step of 1 lays out every width, which takes minutes.
private var widthStep: Int {
    let step = ProcessInfo.processInfo.environment["CORE_LAYOUT_WIDTH_STEP"].flatMap(Int.init)
    return max(1, step ?? defaultWidthStep)
}

/// The fewest blocks whose line ranges and whose line tops match, per iOS version, family and
/// text size, at the default width step.
///
/// A block that differs by ``KnownDifference/quotationMarks`` counts as a match, because the
/// preferred languages decide whether it differs. Runs on the iOS 26.5 and 27.2 simulators, with
/// English, Spanish and French as the first language, gave at least these counts on 2026-12-22,
/// each out of 602 compared blocks. The counts of the largest text size come from 2026-12-25 with
/// English, after every list got room for a number of two digits. Text layout differs between iOS
/// releases, so each version keeps its own floors.
private let matchFloors: [String: [String: (ranges: Int, tops: Int)]] = [
    "26.5": [
        "system smallest": (602, 498),
        "system standard": (602, 485),
        "system largest": (518, 383),
        "helvetica smallest": (602, 466),
        "helvetica standard": (602, 452),
        "helvetica largest": (601, 436),
        "times smallest": (602, 491),
        "times standard": (602, 485),
        "times largest": (600, 470),
    ],
    "27.2": [
        "system smallest": (602, 498),
        "system standard": (602, 485),
        "system largest": (518, 383),
        "helvetica smallest": (602, 466),
        "helvetica standard": (602, 452),
        "helvetica largest": (601, 436),
        "times smallest": (602, 491),
        "times standard": (602, 485),
        "times largest": (600, 470),
    ],
]

/// The iOS version that the tests run on, as its major and minor numbers.
private var systemVersion: String {
    let version = ProcessInfo.processInfo.operatingSystemVersion
    return "\(version.majorVersion).\(version.minorVersion)"
}

@Test(
    "Lines break and stack where TextKit 2 puts them, apart from known differences",
    .enabled(
        if: matchFloors[systemVersion] != nil,
        Comment(
            rawValue: "TextKit 2 lays out text differently on each iOS release, and only iOS 26.5 "
                + "and 27.2 have floors from a real run"
        )
    ),
    arguments: ComparedFamily.allCases
)
func coreLinesMatchTextKit(family: ComparedFamily) throws {
    let fonts = try CoreFontState()
    let samples = try LayoutSamples.all()
    let step = widthStep
    let widths = stride(from: 200, through: 500, by: step).map { CGFloat($0) }
    let floors = step == defaultWidthStep ? matchFloors[systemVersion] : nil
    var report: [String] = []
    for size in TextSize.allCases {
        let style = family.style(for: size)
        var cases = 0
        var rangeMatches = 0
        var topMatches = 0
        var mismatches: [String] = []
        var unexplained: [String] = []
        for sample in samples {
            let source = sample.document.source
            for width in widths {
                for (blockIndex, block) in sample.document.blocks.enumerated() {
                    let differences = try lineDifferences(
                        of: block,
                        source: source,
                        style: style,
                        width: width,
                        fonts: fonts
                    )
                    cases += 1
                    let cause = KnownDifference(
                        sample: sample.name,
                        family: family,
                        differences: differences
                    )
                    let dependsOnLanguage = cause == .quotationMarks
                    if differences.ranges.isEmpty || dependsOnLanguage {
                        rangeMatches += 1
                    }
                    if differences.tops.isEmpty || dependsOnLanguage {
                        topMatches += 1
                    }
                    guard !differences.ranges.isEmpty || !differences.tops.isEmpty else {
                        continue
                    }
                    let block = "\(sample.name) block \(blockIndex) at \(Int(width))"
                    if cause == nil {
                        unexplained.append(block)
                    }
                    for difference in differences.ranges + differences.tops {
                        mismatches.append(
                            "\(block), \(cause?.rawValue ?? "unexplained"): \(difference)"
                        )
                    }
                }
            }
        }
        report.append(
            "\(family) \(size): \(cases) blocks, ranges match \(rangeMatches), tops match "
                + "\(topMatches)"
        )
        report += mismatches.map { "  " + $0 }
        #expect(unexplained.isEmpty, "\(family) \(size) differs unexplained in \(unexplained)")
        if let floor = floors?["\(family) \(size)"] {
            #expect(rangeMatches >= floor.ranges, "\(family) \(size): ranges match \(rangeMatches)")
            #expect(topMatches >= floor.tops, "\(family) \(size): tops match \(topMatches)")
        }
    }
    print(report.joined(separator: "\n"))
}

@Test("A line split over several line groups starts where its text starts")
func splitLineStartsAtItsText() throws {
    let document = TestDocument([
        .code(info: "", lines: [String(repeating: "\u{05E9}", count: 5_000)])
    ])
    let block = try #require(document.blocks.first)
    let layout = try CoreBlockLayout(
        block: block,
        source: SourceSpan(document.source),
        style: TextSize.standard.style,
        width: LayoutSample.width,
        fonts: CoreFontState()
    )
    #expect(layout.textRange(onLinesIn: 0..<layout.height) == 0..<layout.textLength)
}

@Test("A paragraph after a paragraph separator takes its own direction")
func paragraphSeparatorStartsParagraph() throws {
    let fonts = try CoreFontState()
    func layout(of line: String) throws -> CoreBlockLayout {
        let document = TestDocument([.quote([.html(lines: [line])])])
        let block = try #require(document.blocks.first)
        return try CoreBlockLayout(
            block: block,
            source: SourceSpan(document.source),
            style: TextSize.standard.style,
            width: LayoutSample.width,
            fonts: fonts
        )
    }
    let separated = try layout(of: "<div>hello\u{2029}\u{05E9}\u{05DC}\u{05D5}\u{05DD}</div>")
    let alone = try layout(of: "\u{05E9}\u{05DC}\u{05D5}\u{05DD}</div>")
    try #require(separated.lines.count == 2)
    try #require(alone.lines.count == 1)
    #expect(abs(separated.lines[1].bounds.minX - alone.lines[0].bounds.minX) < 0.01)
    #expect(abs(separated.lines[1].bounds.maxX - alone.lines[0].bounds.maxX) < 0.01)
}

@Test("An empty paragraph after a right-to-left paragraph keeps its own direction")
func emptyParagraphKeepsItsDirection() throws {
    let document = TestDocument([
        .quote([.html(lines: ["\u{05E9}\u{05DC}\u{05D5}\u{05DD}\u{2029}\u{2029}b"])])
    ])
    let block = try #require(document.blocks.first)
    let source = SourceSpan(document.source)
    let style = TextSize.standard.style
    let textKit = BlockLayout(block: block, source: source, style: style, width: 340)
    let core = try CoreBlockLayout(
        block: block,
        source: source,
        style: style,
        width: 340,
        fonts: CoreFontState()
    )
    try #require(core.lines.count == 3)
    try #require(textKit.lines.count == 3)
    #expect(abs(core.lines[1].bounds.minX - textKit.lines[1].bounds.minX) < 0.01)
}

/// A block that shows each of its source lines on a line of its own.
enum LineBlock: CaseIterable, Sendable {
    /// Code, whose lines the core lays out as one paragraph.
    case code

    /// HTML, whose lines are a paragraph each.
    case html

    func document(lines: [String]) -> TestDocument {
        switch self {
        case .code: TestDocument([.code(info: "", lines: lines)])
        case .html: TestDocument([.html(lines: lines)])
        }
    }
}

@Test(
    "A line of code or HTML keeps its ink clear of the ink of an earlier line",
    arguments: LineBlock.allCases
)
func inkStaysClearAcrossParagraphs(kind: LineBlock) throws {
    let fonts = try CoreFontState()
    func pitch(of lines: [String]) throws -> CGFloat {
        let document = kind.document(lines: lines)
        let block = try #require(document.blocks.first)
        let layout = try CoreBlockLayout(
            block: block,
            source: SourceSpan(document.source),
            style: TextSize.standard.style,
            width: LayoutSample.width,
            fonts: fonts
        )
        try #require(layout.lines.count == 2)
        return layout.lines[1].baseline - layout.lines[0].baseline
    }
    let marked = try pitch(of: ["p\u{0323}\u{0323}", "A\u{0301}\u{0301}"])
    let plain = try pitch(of: ["p", "A"])
    #expect(marked > plain)
}

/// Checks that empty paragraphs take the lines that TextKit 2 gives them.
///
/// The comparison leaves out where the empty line after a last paragraph that holds only its
/// separator lies. On the iOS 26.5 and 27.2 simulators (2026-12-20), TextKit 2 starts that line
/// 13.8 points below the top of the line above and puts its baseline 11.04 points below its top,
/// where the core uses 14 and 11 from macOS, as its typesetter documents.
@Test(
    "Empty paragraphs take lines as in TextKit 2",
    arguments: [
        ["\u{2029}"], ["\u{2029}\u{2029}"], ["\u{2029}b"], ["a\u{2029}"], ["a\u{2029}\u{2029}b"],
        ["\u{2029}\u{2029}b"], ["a", "\u{2028}"], ["a", "", "", "b"],
        [String(repeating: "a", count: 4_096), "", "", "b", "c"],
    ],
    LineBlock.allCases
)
func emptyParagraphsTakeLines(lines: [String], kind: LineBlock) throws {
    let style = TextSize.standard.style
    let document = kind.document(lines: lines)
    let block = try #require(document.blocks.first)
    let source = SourceSpan(document.source)
    let textKit = BlockLayout(block: block, source: source, style: style, width: LayoutSample.width)
    let core = try CoreBlockLayout(
        block: block,
        source: source,
        style: style,
        width: LayoutSample.width,
        fonts: CoreFontState()
    )
    try #require(core.lines.count == textKit.lines.count)
    let units = Array(core.text.utf16)
    let lineEnds: Set<UInt16> = [0x0A, 0x0C, 0x0D, 0x85, 0x2028, 0x2029]
    let endsAfterEmptyParagraph =
        units.last.map(lineEnds.contains) == true
        && [nil, 0x0A, 0x2029].contains(units.dropLast().last)
    for (index, (line, textKitLine)) in zip(core.lines, textKit.lines).enumerated() {
        #expect(
            core.textRange(onLinesIn: line.baseline..<(line.baseline + 0.01))
                == textKit.textRange(
                    onLinesIn: textKitLine.baseline..<(textKitLine.baseline + 0.01)
                )
        )
        if endsAfterEmptyParagraph, index == core.lines.count - 1 {
            continue
        }
        #expect(abs(line.bounds.minY - textKitLine.bounds.minY) < 0.01)
        #expect(abs(line.baseline - textKitLine.baseline) < 0.01)
    }
    #expect(core.height == textKit.height)
}

@Test("The empty line after a final paragraph separator lies below the paragraph spacing")
func lineAfterFinalSeparatorTakesParagraphSpacing() throws {
    let document = TestDocument([
        .quote([.paragraph([.text("x")]), .code(info: "", lines: ["B\u{2029}"])])
    ])
    let block = try #require(document.blocks.first)
    let source = SourceSpan(document.source)
    let style = TextSize.standard.style
    let textKit = BlockLayout(block: block, source: source, style: style, width: 340)
    let core = try CoreBlockLayout(
        block: block,
        source: source,
        style: style,
        width: 340,
        fonts: CoreFontState()
    )
    try #require(core.lines.count == textKit.lines.count)
    for (line, textKitLine) in zip(core.lines, textKit.lines) {
        #expect(abs(line.bounds.minY - textKitLine.bounds.minY) < 0.01)
        #expect(abs(line.baseline - textKitLine.baseline) < 0.01)
    }
    #expect(core.height == textKit.height)
}

@Test("A vertical tab lays out as a space, and the text keeps it")
func verticalTabLaysOutAsASpace() throws {
    let fonts = try CoreFontState()
    let layouts = try ["x\u{0B}y", "x y"].map { line in
        try coreLayout(of: TestDocument([.code(info: "", lines: [line, "b"])]), fonts: fonts)
    }
    #expect(layouts[0].lines.map(\.bounds) == layouts[1].lines.map(\.bounds))
    #expect(layouts[0].text == "x\u{0B}y\nb")
}

@Test(
    "Each line's box holds its baseline after a lone line separator",
    arguments: [TextSize.standard.style.body.font.pointSize, 48]
)
func lineBoxesHoldBaselines(pointSize: CGFloat) throws {
    var style = TextSize.standard.style
    style.body.font = .systemFont(ofSize: pointSize)
    let document = TestDocument([.paragraph([.text("\u{2028}")])])
    let block = try #require(document.blocks.first)
    let layout = try CoreBlockLayout(
        block: block,
        source: SourceSpan(document.source),
        style: style,
        width: LayoutSample.width,
        fonts: CoreFontState()
    )
    for line in layout.lines {
        #expect(line.bounds.minY <= line.baseline && line.baseline <= line.bounds.maxY)
        #expect(line.bounds.maxY <= layout.height)
    }
    let first = try #require(layout.lines.first)
    #expect(layout.textRange(onLinesIn: first.baseline..<(first.baseline + 0.01)).lowerBound == 0)
}

@Test("Carets, hit tests and selections in a line of code do not depend on the lines around it")
func codeLinesKeepTheirGeometry() throws {
    let fonts = try CoreFontState()
    let lines = [
        "func size(of text: String) -> Int {", "", "\treturn text.count  ", "}",
        "let greeting = \"\u{05E9}\u{05DC}\u{05D5}\u{05DD}, 世界 👩‍💻\"", "e\u{0301} = 1",
    ]
    func layout(of lines: [String]) throws -> CoreBlockLayout {
        try coreLayout(of: TestDocument([.code(info: "", lines: lines)]), fonts: fonts)
    }
    let whole = try layout(of: lines)
    try #require(whole.lines.count == lines.count)
    for (index, line) in lines.enumerated() where !line.isEmpty {
        let start = whole.start(ofLine: index)
        let alone = try layout(of: [line])
        let down = whole.lines[index].baseline - alone.lines[0].baseline
        for offset in 0...line.utf16.count {
            let caret = whole.caretRect(at: start + offset)
            #expect(abs(caret.minX - alone.caretRect(at: offset).minX) < 0.01)
            #expect(whole.lines[index].bounds.minY < caret.midY)
            #expect(whole.lines[index].bounds.maxY > caret.midY)
            let selection = whole.selectionRects(in: start..<start + offset).map(\.rect)
            let expected = alone.selectionRects(in: 0..<offset).map(\.rect)
            #expect(selection.map(\.minX) == expected.map(\.minX))
            #expect(selection.map(\.maxX) == expected.map(\.maxX))
        }
        for x in stride(from: 0, to: alone.contentWidth, by: 5) {
            let middle = alone.lines[0].bounds.midY
            let hit = whole.offset(closestTo: CGPoint(x: x, y: middle + down))
            #expect(hit == start + alone.offset(closestTo: CGPoint(x: x, y: middle)))
        }
    }
}

@Test("Thirty-two short lines of code take less than 1,000 bytes each")
func codeLinesShareOneText() throws {
    let lines = (10..<42).map { "let value\($0) = \($0)" }
    let layout = try coreLayout(
        of: TestDocument([.code(info: "", lines: lines)]),
        fonts: CoreFontState()
    )
    #expect(layout.lines.count == lines.count)
    #expect(layout.retainedBytes < 1_000 * lines.count)
}

@Test("Each tab after the 256th of a line of code lays out as a space, and the text keeps it")
func tabsPastTheLimitLayOutAsSpaces() throws {
    let fonts = try CoreFontState()
    func layout(of end: String) throws -> CoreBlockLayout {
        let line = String(repeating: "\t", count: 256) + end
        return try coreLayout(
            of: TestDocument([.code(info: "", lines: [line, end])]),
            fonts: fonts
        )
    }
    let tabbed = try layout(of: "\t\ta")
    let spaced = try layout(of: "  a")
    #expect(tabbed.lines.count == 2)
    #expect(tabbed.lines[0].bounds == spaced.lines[0].bounds)
    #expect(tabbed.lines[1].bounds.width > spaced.lines[1].bounds.width)
    #expect(tabbed.text.utf16.count { $0 == 0x09 } == 260)
}

@Test(
    "A simplified layout keeps the text and its lines",
    arguments: [CoreBlockLayout.Simplification.systemFonts, .plainText]
)
func simplifiedLayoutKeepsTheText(simplification: CoreBlockLayout.Simplification) throws {
    let document = TestDocument([
        .quote([.paragraph([.text("Grüße 👋"), .lineBreak, .text("שלום\u{0B}abc")])])
    ])
    let block = try #require(document.blocks.first)
    let layouts = try [.none, simplification].map { simplification in
        try CoreBlockLayout(
            block: block,
            source: SourceSpan(document.source),
            style: TextSize.standard.style,
            width: LayoutSample.width,
            fonts: CoreFontState(),
            simplification: simplification
        )
    }
    #expect(layouts[1].text == layouts[0].text)
    #expect(layouts[1].lines.count == layouts[0].lines.count)
    #expect(layouts[1].lines.allSatisfy { $0.bounds.width > 0 })
}

@Test(
    "Lines, points and carets in plain text keep each character whole",
    arguments: [LayoutSample.width, 20]
)
func plainTextKeepsCharactersWhole(width: CGFloat) throws {
    let document = TestDocument.paragraph("a👋b👩‍💻e\u{301}c\u{600}1")
    let layout = try CoreBlockLayout(
        block: #require(document.blocks.first),
        source: SourceSpan(document.source),
        style: TextSize.standard.style,
        width: width,
        fonts: CoreFontState(),
        simplification: .plainText
    )
    let characters: Set = [0, 1, 3, 4, 9, 11, 12, 14]
    #expect(layout.lines.indices.allSatisfy { characters.contains(layout.start(ofLine: $0)) })
    let found = layout.lines.flatMap { line in
        stride(from: line.bounds.minX, through: line.bounds.maxX, by: 1).map {
            layout.offset(closestTo: CGPoint(x: $0, y: line.bounds.midY))
        }
    }
    #expect(Set(found) == characters)
}

@Test("A change of color alone keeps the ligature across it")
func colorChangeKeepsLigature() throws {
    let fonts = try CoreFontState()
    func width(of inlines: [TestInline]) throws -> CGFloat {
        let document = TestDocument([.paragraph(inlines)])
        let block = try #require(document.blocks.first)
        let layout = try CoreBlockLayout(
            block: block,
            source: SourceSpan(document.source),
            style: TextSize.standard.style,
            width: LayoutSample.width,
            fonts: fonts
        )
        return try #require(layout.lines.first).bounds.width
    }
    let linked = try width(of: [
        .link("https://example.com", [.text("\u{0644}")]), .text("\u{0627}"),
    ])
    let plain = try width(of: [.text("\u{0644}\u{0627}")])
    #expect(abs(linked - plain) < 0.01)
}

@Test("A width of 0 sets no limit, as it does for TextKit 2")
func zeroWidthSetsNoLimit() throws {
    let document = TestDocument.paragraph("A quick example here")
    let block = try #require(document.blocks.first)
    let source = SourceSpan(document.source)
    let style = TextSize.standard.style
    let textKit = BlockLayout(block: block, source: source, style: style, width: 0)
    let core = try CoreBlockLayout(
        block: block,
        source: source,
        style: style,
        width: 0,
        fonts: CoreFontState()
    )
    #expect(core.lines.count == textKit.lines.count)
}

@Test(
    "A paragraph that ends with a line break before another takes whole lines",
    arguments: ["\u{2028}", "\u{0C}", "\u{85}"],
    LineBlock.allCases
)
func lineBreakBeforeParagraphTakesWholeLines(lineBreak: String, kind: LineBlock) throws {
    let style = TextSize.standard.style
    let document = kind.document(lines: [lineBreak, "text"])
    let block = try #require(document.blocks.first)
    let source = SourceSpan(document.source)
    let textKit = BlockLayout(block: block, source: source, style: style, width: LayoutSample.width)
    let core = try CoreBlockLayout(
        block: block,
        source: source,
        style: style,
        width: LayoutSample.width,
        fonts: CoreFontState()
    )
    try #require(core.lines.count == textKit.lines.count)
    let last = try #require(core.lines.last)
    let textKitLast = try #require(textKit.lines.last)
    #expect(abs(last.bounds.minY - textKitLast.bounds.minY) < 0.01)
    #expect(abs(last.baseline - textKitLast.baseline) < 0.01)
}

@Test(
    "Many lines of an exact height add up to a whole height without a rounding error",
    arguments: [(1_000, 27.1), (1_500, 27.4), (2, 4_194_304)]
)
func manyExactLinesKeepTheirHeight(count: Int, lineHeight: CGFloat) throws {
    var style = TextSize.standard.style
    style.body.lineHeight = .exact(points: lineHeight)
    let lines = Array(repeating: [TestInline.text("a"), .lineBreak], count: count).joined()
    let document = TestDocument([.paragraph(Array(lines.dropLast()))])
    let block = try #require(document.blocks.first)
    let source = SourceSpan(document.source)
    let textKit = BlockLayout(block: block, source: source, style: style, width: LayoutSample.width)
    let core = try CoreBlockLayout(
        block: block,
        source: source,
        style: style,
        width: LayoutSample.width,
        fonts: CoreFontState()
    )
    try #require(core.lines.count == count)
    #expect(core.height == textKit.height)
    #expect(core.lines.allSatisfy { $0.bounds.maxY <= core.height })
}

@Test(
    "Each line's box ends where the next line's box starts",
    arguments: [(6, nil), (1_500, 27.4)] as [(Int, CGFloat?)]
)
func lineBoxesMeetTheNextLine(count: Int, lineHeight: CGFloat?) throws {
    var style = TextSize.standard.style
    style.body.font = try #require(UIFont(name: "Helvetica", size: 17.1))
    if let lineHeight {
        style.body.lineHeight = .exact(points: lineHeight)
    }
    let lines = Array(repeating: [TestInline.text("a"), .lineBreak], count: count).joined()
    let document = TestDocument([.paragraph(Array(lines.dropLast()))])
    let block = try #require(document.blocks.first)
    let core = try CoreBlockLayout(
        block: block,
        source: SourceSpan(document.source),
        style: style,
        width: LayoutSample.width,
        fonts: CoreFontState()
    )
    try #require(core.lines.count == count)
    for (line, next) in zip(core.lines, core.lines.dropFirst()) {
        #expect(line.bounds.maxY == next.bounds.minY)
    }
    for line in core.lines {
        #expect(
            core.textRange(onLinesIn: line.bounds.minY..<line.bounds.maxY)
                == core.textRange(onLinesIn: line.baseline..<(line.baseline + 0.01))
        )
    }
}

@Test("A strikethrough on a line that starts inside a grapheme cluster stays clear of the gutter")
func strikethroughOnALineThatStartsInsideAClusterStaysClearOfTheGutter() throws {
    let fonts = try CoreFontState()
    let document = TestDocument([
        .list(
            TestList(items: [(false, [.paragraph([.strikethrough([.text("abc \u{0301}d")])])])])
        )
    ])
    let block = try #require(document.blocks.first)
    let core = try CoreBlockLayout(
        block: block,
        source: SourceSpan(document.source),
        style: TextSize.standard.style,
        width: 52,
        fonts: fonts
    )
    let text = core.text
    let mark = try #require(text.utf16.firstIndex(of: 0x0301)).utf16Offset(in: text)
    let letter = try #require(text.utf16.firstIndex(of: UInt16(UInt8(ascii: "a"))))
        .utf16Offset(in: text)
    let second = try #require(core.lines.dropFirst().first)
    let secondLine = core.textRange(onLinesIn: second.baseline..<(second.baseline + 0.01))
    try #require(secondLine.lowerBound == mark)
    let gutter = core.caretRect(at: letter).minX
    let strikes = core.rectangles(lines: core.lines.indices, scale: 2).filter {
        $0.kind == .strikethrough
    }
    #expect(strikes.count > 1)
    for strike in strikes {
        #expect(strike.frame.minX >= gutter - 0.5, "\(strike.frame) against a gutter of \(gutter)")
    }
}

@Test(
    "An underline stays clear of the marks that rise from the next line, so a tap on it finds its link"
)
func underlineStaysClearOfMarksFromTheNextLine() throws {
    var style = TextSize.standard.style
    style.link.isUnderlined = true
    let document = TestDocument([
        .paragraph([
            .link("https://example.com", [.text("AAAA")]), .lineBreak,
            .text("A" + String(repeating: "\u{0301}", count: 5)),
        ])
    ])
    let block = try #require(document.blocks.first)
    let core = try CoreBlockLayout(
        block: block,
        source: SourceSpan(document.source),
        style: style,
        width: LayoutSample.width,
        fonts: CoreFontState()
    )
    let underline = try #require(
        core.rectangles(lines: core.lines.indices, scale: 2).first { $0.kind == .underline }
    )
    let middle = CGPoint(x: underline.frame.midX, y: underline.frame.midY)
    let link = try #require(core.links.first)
    #expect(link.frames.contains { $0.contains(middle) }, "\(link.frames) against \(middle)")
}

/// A line that does not wrap, with a span on each pair of its letters.
enum LineOfSpans: String, CaseIterable, Sendable {
    /// A strikethrough, which the change of font inside each pair splits into two parts.
    case strikethrough
    case links
    case codeSpans

    func document(pairs: Int) -> TestDocument {
        switch self {
        case .strikethrough:
            let text = String(repeating: "a字", count: pairs)
            return .init([.paragraph([.strikethrough([.text(text)])])])
        case .links:
            return .init([
                .paragraph(
                    (0..<pairs).flatMap { _ in
                        [TestInline.link("https://example.com", [.text("a")]), .text("字")]
                    }
                )
            ])
        case .codeSpans:
            return .init([
                .paragraph((0..<pairs).flatMap { _ in [TestInline.code("a"), .text("字")] })
            ])
        }
    }
}

@Test(
    "The layout reads a line's clusters from the core only for a hit test, and then once",
    arguments: LineOfSpans.allCases
)
func layoutReadsTheClustersOfALineForAHitTest(line: LineOfSpans) throws {
    let document = line.document(pairs: 200)
    let block = try #require(document.blocks.first)
    let core = try CoreBlockLayout(
        block: block,
        source: SourceSpan(document.source),
        style: TextSize.standard.style,
        width: 0,
        fonts: CoreFontState()
    )
    try #require(core.lines.count == 1)
    #expect(core.clusterReadCount == 0)

    let besideTheText = CGPoint(x: core.lines[0].bounds.maxX + 50, y: core.lines[0].baseline)
    #expect(core.characterRange(at: besideTheText)?.upperBound == core.textLength)
    #expect(core.clusterReadCount == 1)
}
