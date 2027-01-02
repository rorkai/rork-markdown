import CoreText
import Testing
import UIKit

@testable import RorkMarkdown

/// A line of text whose carets the core and TextKit 2 place.
struct CaretSample: CustomTestStringConvertible, Sendable {
    let name: String
    let text: String

    /// How far in points a caret may lie from the one that TextKit 2 places.
    ///
    /// In a line that holds right-to-left text, a combining mark or text in a fallback font,
    /// TextKit 2 puts the caret between two glyphs that kern where the boundary would lie without
    /// the kerning, as `CTLineGetOffsetForStringIndex` does. The core puts it on the glyphs'
    /// edge, which lay at most 0.33 points away in these samples on the iOS 26.5 and 27.2
    /// simulators (2026-12-18). A caret on the wrong edge of a grapheme cluster lies several
    /// points away.
    var tolerance: CGFloat = 0.01

    var testDescription: String { name }

    /// Samples whose glyphs the core places where Core Text places them.
    static let placedLikeCoreText: [CaretSample] = [
        CaretSample(name: "Latin", text: "Family offices, café and naïve résumé"),
        CaretSample(name: "combining marks", text: "e\u{301}e\u{301} and n\u{303}o"),
        CaretSample(name: "CJK", text: "日本語のテキストと한국어"),
        CaretSample(name: "Hangul jamo", text: "\u{1100}\u{1161}\u{11A8} and \u{1112}\u{1161}"),
        CaretSample(name: "Thai", text: "สวัสดีครับ ภาษาไทย"),
        CaretSample(name: "Lao", text: "ສະບາຍດີ ແມ່ນ້ຳ"),
        CaretSample(name: "Khmer", text: "សួស្តី ភ្លើង"),
        CaretSample(name: "Arabic", text: "السلام عليكم ورحمة الله", tolerance: 1),
        CaretSample(name: "Hebrew", text: "שלום עולם, מה שלומך?", tolerance: 1),
        CaretSample(name: "pointed Hebrew", text: "לֹו שָׁלוֹם", tolerance: 1),
        CaretSample(
            name: "Hebrew in a left-to-right line",
            text: "Say שלום עולם to everyone",
            tolerance: 1
        ),
        CaretSample(
            name: "Latin and digits in a right-to-left line",
            text: "مرحبا hello 123 عالم",
            tolerance: 1
        ),
        CaretSample(name: "numbers in Arabic", text: "العدد ١٢٣ والعدد 456 هنا", tolerance: 1),
    ]

    /// Burmese, in which the core has more caret stops than TextKit 2.
    ///
    /// Vowel signs such as U+102C are grapheme clusters of their own. TextKit 2 gives such a sign
    /// and its letter one caret, and the core puts a second one between them, where a `Character`
    /// ends too (iOS 26.5 and 27.2 simulators, 2026-12-22).
    static let burmese = CaretSample(name: "Burmese", text: "မင်္ဂလာပါ ကျေးဇူး")

    /// Every sample, also those whose emoji and Devanagari the core advances otherwise than Core
    /// Text.
    static let all: [CaretSample] =
        placedLikeCoreText + [
            CaretSample(name: "emoji", text: "Family 👨‍👩‍👧 flags 🇯🇵🇺🇸 and 👍🏽!"),
            CaretSample(name: "Devanagari", text: "नमस्ते क्षत्रिय हिन्दी"),
        ]
}

/// A caret that TextKit 2 places on a line, as the position that the core names it by.
private struct TextKitCaret {
    let x: CGFloat
    let position: CoreDisplayList.TextPosition
}

/// The width that the core and TextKit lay out the samples at, wider than every sample's line.
private let lineWidth: CGFloat = 1_000

/// Returns the core's display list of one paragraph in the system font at 17 points, with the
/// fonts that fallback picks for the text that the system font cannot show.
private func coreDisplayList(
    _ text: String,
    width: CGFloat = lineWidth
) throws -> CoreDisplayList {
    let state = try CoreFontState()
    let instance = try state.add(UIFont.systemFont(ofSize: 17))
    return try state.displayList(
        for: text,
        runs: [
            CoreFontState.StyleRun(range: 0..<text.utf8.count, fontInstance: instance, textStyle: 0)
        ],
        style: CoreFontState.ParagraphStyle(width: width)
    )
}

/// Returns the carets that TextKit 2 places on the first line of a paragraph in the system font
/// at 17 points, with x measured from the text container's left edge.
///
/// TextKit reports the leading and the trailing edge of each grapheme cluster that it finds. The
/// leading edge at a cluster's start is the downstream caret of that offset, and the trailing
/// edge is the upstream caret of the offset where the cluster ends.
private func textKitCarets(_ text: String) throws -> [TextKitCaret] {
    let storage = NSTextContentStorage()
    let layoutManager = NSTextLayoutManager()
    storage.addTextLayoutManager(layoutManager)
    let container = NSTextContainer(size: CGSize(width: lineWidth, height: 0))
    container.lineFragmentPadding = 0
    layoutManager.textContainer = container
    storage.attributedString = NSAttributedString(
        string: text,
        attributes: [.font: UIFont.systemFont(ofSize: 17)]
    )
    layoutManager.ensureLayout(for: layoutManager.documentRange)
    let start = layoutManager.documentRange.location
    var edges: [(x: CGFloat, offset: Int, isLeading: Bool)] = []
    layoutManager.enumerateCaretOffsetsInLineFragment(at: start) { x, location, isLeading, _ in
        edges.append((x, storage.offset(from: start, to: location), isLeading))
    }
    let starts = Set(edges.map(\.offset)).sorted()
    let length = text.utf16.count
    return edges.map { edge in
        if edge.isLeading {
            return TextKitCaret(x: edge.x, position: .init(offset: edge.offset))
        }
        let end = starts.first { $0 > edge.offset } ?? length
        return TextKitCaret(
            x: edge.x,
            position: .init(offset: end, affinity: end == length ? .downstream : .upstream)
        )
    }
}

@Test(
    "Each caret lies where TextKit 2 puts it",
    arguments: CaretSample.placedLikeCoreText + [CaretSample.burmese]
)
func caretsLieWhereTextKitPutsThem(sample: CaretSample) throws {
    let displayList = try coreDisplayList(sample.text)
    let carets = try textKitCarets(sample.text)
    #expect(!carets.isEmpty)
    var mismatches: [String] = []
    for caret in carets {
        let x = try displayList.caretRect(for: caret.position).minX
        if abs(x - caret.x) > sample.tolerance {
            mismatches.append(
                "\(caret.position.offset) \(caret.position.affinity) at \(x) instead of \(caret.x)"
            )
        }
    }
    #expect(mismatches.isEmpty, "\(mismatches.joined(separator: ", "))")
}

@Test(
    "An offset where TextKit 2 has no caret stop lies inside a grapheme cluster for the core",
    arguments: CaretSample.all
)
func offsetsWithoutATextKitStopShareTheStartCaret(sample: CaretSample) throws {
    let displayList = try coreDisplayList(sample.text)
    let starts = Set(try textKitCarets(sample.text).map(\.position.offset))
    var clusterStart = 0
    var inside: [Int] = []
    for offset in 0..<sample.text.utf16.count {
        if starts.contains(offset) {
            clusterStart = offset
            continue
        }
        let caret = try displayList.caretRect(for: .init(offset: offset))
        if caret != (try displayList.caretRect(for: .init(offset: clusterStart))) {
            inside.append(offset)
        }
    }
    #expect(inside.isEmpty, "the core has a caret stop at \(inside)")
}

@MainActor
@Test(
    "The place closest to a caret at the middle of its line has that caret",
    arguments: CaretSample.all + [CaretSample.burmese]
)
func placeClosestToACaretHasThatCaret(sample: CaretSample) throws {
    let document = TestDocument([.paragraph([.text(sample.text)])])
    let text = try document.texts(width: lineWidth, fonts: CoreFontState())[0]
    try #require(text.layout.lines.count == 1)
    let middle = text.layout.lines[0].bounds.midY
    for caret in try textKitCarets(sample.text) {
        let (offset, affinity) = (caret.position.offset, caret.position.affinity)
        let rect = text.caretRect(at: offset, isUpstream: affinity == .upstream)
        let closest = try #require(text.caret(closestTo: CGPoint(x: rect.minX, y: middle)))
        #expect(
            text.caretRect(at: closest.offset, isUpstream: closest.isUpstream) == rect,
            "\(caret.position) found \(closest)"
        )
    }
}

@Test(
    "The grapheme clusters of a line give every range on it the edges of its selection",
    arguments: CaretSample.all + [
        CaretSample.burmese,
        CaretSample(name: "kerning", text: "AVAVA To. fi ffl"),
        CaretSample(name: "tabs and spaces", text: "a\tb  \tc   "),
        CaretSample(name: "line start inside a cluster", text: "abc \u{0301}d abc"),
    ],
    [lineWidth, 60]
)
func graphemeEdgesPlaceEveryRange(sample: CaretSample, width: CGFloat) throws {
    let displayList = try coreDisplayList(sample.text, width: width)
    var mismatches: [String] = []
    for (groupIndex, group) in displayList.lineGroups.enumerated() {
        for (lineIndex, line) in group.lines.enumerated() {
            let clusters = try displayList.graphemeEdges(
                ofLine: lineIndex,
                inLineGroup: groupIndex
            )
            for start in line.textRange {
                for end in (start + 1)...line.textRange.upperBound {
                    let extents = clusters.covered(by: start..<end).contiguousExtents()
                    let selected = try displayList.selectionRects(for: start..<end, in: .infinite)
                        .map(\.rect)
                    let agree =
                        extents.count == selected.count
                        && zip(extents, selected).allSatisfy {
                            abs($0.lowerBound - $1.minX) < 0.001
                                && abs($0.upperBound - $1.maxX) < 0.001
                        }
                    if !agree {
                        mismatches.append("\(start)..<\(end): \(extents) not \(selected)")
                    }
                }
            }
        }
    }
    #expect(mismatches.isEmpty, "\(mismatches.joined(separator: "\n"))")
}

@Test("Clusters far along a line lie side by side where the core selects them as one")
func distantClustersLieSideBySide() throws {
    let text = String(repeating: "a字", count: 1_000)
    let displayList = try coreDisplayList(text, width: 100_000)
    let selected = try displayList.selectionRects(for: 0..<text.utf16.count, in: .infinite)
    let clusters = try displayList.graphemeEdges(ofLine: 0, inLineGroup: 0)
    #expect(clusters.count == text.count)
    #expect(clusters[...].contiguousExtents().count == selected.count)
}

@Test("A range across more lines than the first array holds gives a rectangle for each line")
func lineRectsCoverEveryLine() throws {
    let state = try CoreFontState()
    let instance = try state.add(UIFont.systemFont(ofSize: 17))
    let text = String(repeating: "word ", count: 20)
    let displayList = try state.displayList(
        for: text,
        runs: [
            CoreFontState.StyleRun(range: 0..<text.utf8.count, fontInstance: instance, textStyle: 0)
        ],
        style: CoreFontState.ParagraphStyle(width: 50)
    )
    let lineCount = displayList.lineGroups.reduce(0) { $0 + $1.lines.count }
    let rects = try displayList.lineRects(for: 0..<text.utf16.count, in: .infinite)
    #expect(lineCount > 8)
    #expect(rects.count == lineCount)
    #expect(zip(rects, rects.dropFirst()).allSatisfy { $0.minY < $1.minY })
}

@Test("A formula typesets in the system's math font, with its script in a smaller instance")
func formulaTypesetsInTheMathFontAtItsScriptSize() throws {
    let state = try CoreFontState()
    let math = CTFontCreateWithName("STIXTwoMath-Regular" as CFString, 19, nil)
    try #require(CTFontCopyPostScriptName(math) as String == "STIXTwoMath-Regular")
    let textFont = try state.add(UIFont.systemFont(ofSize: 17))
    let mathFont = try state.add(math)
    let before = "Then "
    let formula = "\u{2066}x^2\u{2069}"
    let paragraph = before + formula + " grows."
    let start = before.utf8.count
    let displayList = try state.displayList(
        for: paragraph,
        runs: [
            CoreFontState.StyleRun(
                range: 0..<paragraph.utf8.count,
                fontInstance: textFont,
                textStyle: 0
            )
        ],
        style: CoreFontState.ParagraphStyle(width: 300),
        formulas: CoreFontState.Formulas(
            formulas: [
                CoreFontState.Formula(
                    range: start..<start + formula.utf8.count,
                    identity: 5,
                    isClosed: true,
                    isDisplay: false
                )
            ],
            mathFont: mathFont,
            textFonts: CoreFontState.FormulaTextFonts(
                regular: textFont,
                bold: textFont,
                italic: textFont,
                boldItalic: textFont,
                sansSerif: textFont,
                monospace: textFont
            ),
            textStyle: 1,
            errorTextStyle: 2,
            ruleColorRole: 0
        )
    )
    #expect(try displayList.formulasShownAsSource().isEmpty)
    let group = try #require(displayList.lineGroups.first)
    #expect(group.inlineBoxCount == 1)
    let sizes = (0..<group.runCount).compactMap { index in
        state.font(at: group.run(at: index).fontInstance).map(CTFontGetSize)
    }
    #expect(sizes.contains(17))
    #expect(sizes.contains(19))
    #expect(sizes.contains { $0 > 12 && $0 < 15 })
}
