import Testing
import UIKit

@testable import RorkMarkdown

/// A paragraph whose indents and tab stops the core and TextKit 2 lay out alike.
struct ParagraphStyleSample: CustomTestStringConvertible, Sendable {
    let name: String
    let text: String
    var width: CGFloat = 200
    var direction: NSWritingDirection = .natural
    var firstLineHeadIndent: CGFloat = 0
    var headIndent: CGFloat = 0
    var tailIndent: CGFloat = 0

    /// The locations of tab stops with natural alignment, or nil for TextKit's default stops.
    var tabStops: [CGFloat]?
    var defaultTabInterval: CGFloat = 0

    /// The PostScript name of the font that both engines lay the sample out in, or nil for the
    /// system font.
    var fontName: String?

    /// The size in points of the font that both engines lay the sample out in.
    var pointSize: CGFloat = 17

    var testDescription: String { name }

    /// The font that both engines lay the sample out in, or nil when the system lacks the named
    /// font.
    var font: UIFont? {
        guard let fontName else {
            return .systemFont(ofSize: pointSize)
        }
        return UIFont(name: fontName, size: pointSize)
    }

    static let all: [ParagraphStyleSample] = [
        ParagraphStyleSample(
            name: "Latin with every indent",
            text: "The quick brown fox jumps over the lazy dog and keeps running far away",
            firstLineHeadIndent: 12,
            headIndent: 30,
            tailIndent: -20
        ),
        ParagraphStyleSample(
            name: "a tail indent from the start edge",
            text: "The quick brown fox jumps over the lazy dog and keeps running far away",
            headIndent: 10,
            tailIndent: 150
        ),
        ParagraphStyleSample(
            name: "line ends that start a paragraph and those that do not",
            text: "First\u{2028}second\nthird\u{2029}fourth\u{85}fifth\u{C}sixth",
            firstLineHeadIndent: 12,
            headIndent: 30
        ),
        ParagraphStyleSample(
            name: "tab stops after a head indent",
            text: "a\tb\tc\td\te\tf\tg",
            width: 400,
            firstLineHeadIndent: 40,
            headIndent: 40,
            tabStops: [30, 80],
            defaultTabInterval: 50
        ),
        ParagraphStyleSample(
            name: "tabs that wrap",
            text: "one\ttwo\tthree\tfour\tfive\tsix",
            width: 150,
            firstLineHeadIndent: 10,
            headIndent: 20,
            tabStops: [30, 80],
            defaultTabInterval: 50
        ),
        ParagraphStyleSample(
            name: "tab stops out of order",
            text: "a\tb\tc\td",
            width: 400,
            tabStops: [80, 30],
            defaultTabInterval: 40
        ),
        ParagraphStyleSample(
            name: "a tab past the last stop",
            text: "a\tb\tc\td",
            width: 400,
            tabStops: [30, 80]
        ),
        ParagraphStyleSample(
            name: "default stops after a head indent",
            text: "a\tb\tc",
            width: 400,
            firstLineHeadIndent: 40,
            headIndent: 40
        ),
        ParagraphStyleSample(
            name: "a list item",
            text: "•\tAn item whose text wraps onto a second line under its first word",
            headIndent: 24,
            tabStops: [24],
            defaultTabInterval: 24
        ),
        ParagraphStyleSample(
            name: "a code block",
            text: "func a() {\n\treturn 1\n\t\tdone\n}",
            width: 300,
            direction: .leftToRight,
            firstLineHeadIndent: 16,
            headIndent: 16,
            tailIndent: -16,
            tabStops: (1...8).map { 16 + CGFloat($0) * 28 },
            defaultTabInterval: 28
        ),
        ParagraphStyleSample(
            name: "Hebrew tabs in a paragraph whose text runs right to left",
            text: "שלום\tעולם\tמה\tשלומך",
            width: 300,
            firstLineHeadIndent: 20,
            headIndent: 20,
            tailIndent: -15,
            tabStops: [30, 80],
            defaultTabInterval: 50
        ),
        ParagraphStyleSample(
            name: "Hebrew tabs in a paragraph that the style makes right to left",
            text: "שלום\tעולם\tמה\tשלומך",
            width: 300,
            direction: .rightToLeft,
            firstLineHeadIndent: 20,
            headIndent: 20,
            tailIndent: -15,
            tabStops: [30, 80],
            defaultTabInterval: 50
        ),
        ParagraphStyleSample(
            name: "Hebrew that wraps in a paragraph that the style makes right to left",
            text: "שלום עולם מה שלומך היום חברים יקרים שלי",
            width: 150,
            direction: .rightToLeft,
            firstLineHeadIndent: 10,
            headIndent: 30,
            tailIndent: -20
        ),
        ParagraphStyleSample(
            name: "Hebrew that wraps in a paragraph whose text runs right to left",
            text: "שלום עולם מה שלומך היום חברים יקרים שלי",
            width: 150,
            firstLineHeadIndent: 10,
            headIndent: 30,
            tailIndent: -20
        ),
        ParagraphStyleSample(
            name: "a list item that the style makes right to left",
            text: "•\tפריט עם טקסט ארוך שעובר לשורה שנייה מתחת",
            direction: .rightToLeft,
            firstLineHeadIndent: 16,
            headIndent: 40,
            tailIndent: -16,
            tabStops: [40],
            defaultTabInterval: 24
        ),
        ParagraphStyleSample(
            name: "a short last word under a first-line indent",
            text: "aaa bbb ccc ddd",
            width: 130,
            firstLineHeadIndent: 30
        ),
        ParagraphStyleSample(
            name: "a tab that ends the line before an indented one",
            text: "abc\txyz",
            width: 60,
            headIndent: 30,
            tabStops: [48]
        ),
        ParagraphStyleSample(
            name: "a pen just short of a stop of the interval",
            text: "aOP\ta",
            width: 50,
            tabStops: [0],
            defaultTabInterval: 32
        ),
        ParagraphStyleSample(
            name: "a tail indent that leaves no room after the head indent",
            text: "aaa bbb ccc ddd",
            width: 100,
            firstLineHeadIndent: 60,
            tailIndent: -60
        ),
        ParagraphStyleSample(
            name: "a head indent wider than the width",
            text: "aaa bbb ccc ddd eee fff ggg hhh iii jjj kkk lll mmm",
            width: 100,
            firstLineHeadIndent: 120,
            headIndent: 120
        ),
        ParagraphStyleSample(
            name:
                "a head indent wider than the width in a paragraph that the style makes right to left",
            text: "aaa bbb ccc ddd eee fff ggg hhh iii jjj kkk lll mmm",
            width: 100,
            direction: .rightToLeft,
            firstLineHeadIndent: 120,
            headIndent: 120
        ),
        ParagraphStyleSample(
            name:
                "a paragraph that fits with its tab stops measured from the left edge of the width",
            text: "a\tshort text",
            width: 300,
            firstLineHeadIndent: 40,
            headIndent: 40,
            tabStops: [45, 250]
        ),
        ParagraphStyleSample(
            name: "Hebrew that fits with its tab stops measured from the left edge of the width",
            text: "א\tשלום עולם",
            width: 300,
            firstLineHeadIndent: 40,
            headIndent: 40,
            tabStops: [45, 250]
        ),
        ParagraphStyleSample(
            name: "a paragraph too long to fit with its tab stops measured from the left edge",
            text: "a\tshort text and some more words after it",
            width: 300,
            firstLineHeadIndent: 40,
            headIndent: 40,
            tabStops: [45, 250]
        ),
        ParagraphStyleSample(
            name: "a tab that hangs after a paragraph that fits with its stops from the left edge",
            text: "a\tshort text\t\nnext",
            width: 300,
            firstLineHeadIndent: 40,
            headIndent: 40,
            tabStops: [45, 250],
            defaultTabInterval: 50
        ),
        ParagraphStyleSample(
            name: "a tab at the end of a paragraph too wide with its stops from the left edge",
            text: "a\tb\t",
            width: 50,
            firstLineHeadIndent: 16,
            headIndent: 16
        ),
        ParagraphStyleSample(
            name:
                "a tab that fits its box after a paragraph too wide with stops from the left edge",
            text: "a\tb\t\t",
            width: 70,
            firstLineHeadIndent: 40,
            headIndent: 40,
            tabStops: [50, 62, 80]
        ),
        ParagraphStyleSample(
            name: "characters of more than one code unit after tabs",
            text: "a\te\u{301}\t\u{1F44D}\u{1F3FD} x",
            width: 300
        ),
        ParagraphStyleSample(
            name:
                "text after a tab that exactly fills the width in a font with 1,000 units to the em",
            text: "a\tnil",
            width: 49,
            firstLineHeadIndent: 12,
            headIndent: 12,
            tabStops: [20, 40],
            fontName: "HelveticaNeue"
        ),
        ParagraphStyleSample(
            name: "longer text after a tab that exactly fills the width in the same font",
            text: "a\tgoat",
            width: 66,
            firstLineHeadIndent: 12,
            headIndent: 12,
            tabStops: [20, 40],
            fontName: "HelveticaNeue"
        ),
        ParagraphStyleSample(
            name: "a tab after text that ends a thousandth of a point before a default stop",
            text: "hrw\ta",
            width: 45,
            fontName: "HelveticaNeue"
        ),
        ParagraphStyleSample(
            name: "the same text a thousandth of a point before a stop after an earlier tab",
            text: "a\thrw\ta",
            width: 73,
            tabStops: [28, 56, 84],
            fontName: "HelveticaNeue"
        ),
        ParagraphStyleSample(
            name: "the same text a thousandth of a point before a stop in an indented box",
            text: "hrw\ta",
            width: 57,
            firstLineHeadIndent: 12,
            headIndent: 12,
            tabStops: [40, 68],
            fontName: "HelveticaNeue"
        ),
        ParagraphStyleSample(
            name: "a tab after text that ends less than a thousandth of a point before a stop",
            text: "sweet\ta",
            width: 60,
            tabStops: [45, 75],
            fontName: "HelveticaNeue"
        ),
        ParagraphStyleSample(
            name: "text that ends less than a thousandth of a point before a stop after a tab",
            text: "\thrw\ta",
            width: 73,
            fontName: "HelveticaNeue"
        ),
        ParagraphStyleSample(
            name: "a tab after text that ends on a stop of the interval within rounding",
            text: "accost\tx",
            width: 72,
            tabStops: [],
            defaultTabInterval: 18,
            fontName: "HelveticaNeue",
            pointSize: 18
        ),
        ParagraphStyleSample(
            name: "the same after an earlier tab that takes a stop of the interval",
            text: "a\tbear\tx",
            width: 62,
            tabStops: [],
            defaultTabInterval: 20,
            fontName: "HelveticaNeue",
            pointSize: 10
        ),
        ParagraphStyleSample(
            name: "right-to-left text after a tab that exactly fills the room before a left stop",
            text: "after\tdate",
            width: 70,
            direction: .rightToLeft,
            fontName: "HelveticaNeue",
            pointSize: 14
        ),
        ParagraphStyleSample(
            name: "right-to-left text after a tab that fills the room before a left stop in parts",
            text: "dot\tx",
            width: 29,
            direction: .rightToLeft,
            fontName: "HelveticaNeue",
            pointSize: 14
        ),
        ParagraphStyleSample(
            name: "text a thousandth of a point before a stop after a tab that follows other text",
            text: "12\thrw\ta",
            width: 73,
            fontName: "HelveticaNeue"
        ),
        ParagraphStyleSample(
            name: "a paragraph that fits only with stops from the left edge of the width",
            text: "a\tbear",
            width: 66,
            firstLineHeadIndent: 12,
            headIndent: 12,
            tabStops: [20, 40, 85],
            fontName: "HelveticaNeue"
        ),
        ParagraphStyleSample(
            name: "the same paragraph with a tab that hangs at its end",
            text: "a\tbear\t",
            width: 66,
            firstLineHeadIndent: 12,
            headIndent: 12,
            tabStops: [20, 40, 85],
            fontName: "HelveticaNeue"
        ),
        ParagraphStyleSample(
            name: "a tab after spaces that reach a stop of an interval that Float cannot hold",
            text: "    \tx",
            width: 40,
            tabStops: [],
            defaultTabInterval: 16.68,
            fontName: "HelveticaNeue",
            pointSize: 15
        ),
        ParagraphStyleSample(
            name: "right-to-left text as wide as its box between indents that Float cannot hold",
            text: "xx",
            width: 90,
            direction: .rightToLeft,
            firstLineHeadIndent: 2.1,
            headIndent: 2.1,
            tailIndent: -72.361,
            fontName: "HelveticaNeue",
            pointSize: 15
        ),
    ]

    /// The paragraph style that TextKit lays the sample out with, which breaks lines with the same
    /// strategy as the renderer.
    var paragraphStyle: NSParagraphStyle {
        let style = NSMutableParagraphStyle()
        style.lineBreakStrategy = .hangulWordPriority
        style.baseWritingDirection = direction
        style.firstLineHeadIndent = firstLineHeadIndent
        style.headIndent = headIndent
        style.tailIndent = tailIndent
        if let tabStops {
            style.tabStops = tabStops.map { NSTextTab(textAlignment: .natural, location: $0) }
        }
        style.defaultTabInterval = defaultTabInterval
        return style
    }

    /// The paragraph style that the core lays the sample out with.
    var coreStyle: CoreFontState.ParagraphStyle {
        CoreFontState.ParagraphStyle(
            width: width,
            baseWritingDirection: direction,
            firstLineHeadIndent: firstLineHeadIndent,
            headIndent: headIndent,
            tailIndent: tailIndent,
            tabStops: tabStops.map { stops in
                stops.map { CoreFontState.TabStop(location: $0) }
            } ?? CoreFontState.TabStop.defaultStops,
            defaultTabInterval: defaultTabInterval
        )
    }
}

/// A line of a paragraph, with the horizontal edges of the characters that start it or follow a
/// tab.
private struct LineFragment: Equatable, CustomStringConvertible {
    var range: Range<Int>
    var edges: [Int: ClosedRange<CGFloat>]

    /// The offsets of the characters whose text runs right to left, which start at their right
    /// edge.
    var rightToLeft: Set<Int> = []

    var description: String {
        let listed = edges.keys.sorted().map { offset in
            let edge = edges[offset] ?? 0...0
            return "\(offset): \(edge.lowerBound)...\(edge.upperBound)"
        }
        return "\(range) [\(listed.joined(separator: ", "))]"
    }
}

/// Returns the offsets of the characters that start a line or follow a tab, apart from tabs and
/// the characters that end a line, and apart from a line that starts inside a character, such as
/// a combining mark after a space, where neither engine has a whole character to measure.
private func checkedOffsets(in text: String, lines: [Range<Int>]) -> Set<Int> {
    let units = Array(text.utf16)
    let characters = Set(text.indices.map { $0.utf16Offset(in: text) })
    var offsets = Set(lines.map(\.lowerBound))
    for (offset, unit) in units.enumerated() where unit == 0x09 {
        offsets.insert(offset + 1)
    }
    let skipped: Set<UInt16> = [0x09, 0x0A, 0x0C, 0x0D, 0x85, 0x2028, 0x2029]
    return offsets.filter {
        $0 < units.count && characters.contains($0) && !skipped.contains(units[$0])
    }
}

/// Returns the UTF-16 range of the character that starts at `offset`, so that a query covers
/// its whole grapheme cluster.
private func characterRange(in text: String, at offset: Int) -> Range<Int> {
    let start = String.Index(utf16Offset: offset, in: text)
    return offset..<text.index(after: start).utf16Offset(in: text)
}

/// Lays the sample out with TextKit 2 in `font`.
private func textKitLines(_ sample: ParagraphStyleSample, font: UIFont) -> [LineFragment] {
    let storage = NSTextContentStorage()
    let layoutManager = NSTextLayoutManager()
    storage.addTextLayoutManager(layoutManager)
    let container = NSTextContainer(size: CGSize(width: sample.width, height: 0))
    container.lineFragmentPadding = 0
    layoutManager.textContainer = container
    storage.attributedString = NSAttributedString(
        string: sample.text,
        attributes: [.font: font, .paragraphStyle: sample.paragraphStyle]
    )
    layoutManager.ensureLayout(for: layoutManager.documentRange)
    let start = layoutManager.documentRange.location
    var ranges: [Range<Int>] = []
    layoutManager.enumerateTextLayoutFragments(from: start, options: [.ensuresLayout]) { fragment in
        let base = storage.offset(from: start, to: fragment.rangeInElement.location)
        for line in fragment.textLineFragments {
            let range = line.characterRange
            ranges.append(base + range.location..<base + range.location + range.length)
        }
        return true
    }
    let checked = checkedOffsets(in: sample.text, lines: ranges)
    return ranges.map { range in
        var edges: [Int: ClosedRange<CGFloat>] = [:]
        for offset in checked where range.contains(offset) {
            let length = characterRange(in: sample.text, at: offset).count
            guard let location = storage.location(start, offsetBy: offset),
                let end = storage.location(location, offsetBy: length),
                let character = NSTextRange(location: location, end: end)
            else {
                continue
            }
            layoutManager.enumerateTextSegments(in: character, type: .standard, options: []) {
                _,
                rect,
                _,
                _ in
                edges[offset] = rect.minX...rect.maxX
                return false
            }
        }
        return LineFragment(range: range, edges: edges)
    }
}

/// Lays the sample out with the core in `font`.
private func coreLines(_ sample: ParagraphStyleSample, font: UIFont) throws -> [LineFragment] {
    let state = try CoreFontState()
    let instance = try state.add(font)
    let displayList = try state.displayList(
        for: sample.text,
        runs: [
            CoreFontState.StyleRun(
                range: 0..<sample.text.utf8.count,
                fontInstance: instance,
                textStyle: 0
            )
        ],
        style: sample.coreStyle
    )
    let ranges = displayList.lineGroups.flatMap(\.lines).map(\.textRange)
    let checked = checkedOffsets(in: sample.text, lines: ranges)
    return try ranges.map { range in
        var line = LineFragment(range: range, edges: [:])
        for offset in checked where range.contains(offset) {
            let character = characterRange(in: sample.text, at: offset)
            let rects = try displayList.selectionRects(for: character, in: .infinite)
            if let first = rects.first {
                line.edges[offset] = first.rect.minX...first.rect.maxX
                if first.writingDirection == .rightToLeft {
                    line.rightToLeft.insert(offset)
                }
            }
        }
        return line
    }
}

/// Compares the line ranges, and the edge where each checked character starts in its direction,
/// because that edge is where the indents and tab stops put it.
@Test(
    "Lines break and their text lies where TextKit 2 puts them under indents and tab stops",
    arguments: ParagraphStyleSample.all
)
func indentsAndTabStopsPlaceTextAsTextKitDoes(sample: ParagraphStyleSample) throws {
    let font = try #require(sample.font)
    let expected = textKitLines(sample, font: font)
    let lines = try coreLines(sample, font: font)
    #expect(lines.map(\.range) == expected.map(\.range))
    var mismatches: [String] = []
    for (line, textKit) in zip(lines, expected) where line.range == textKit.range {
        for (offset, edge) in textKit.edges {
            let start =
                line.rightToLeft.contains(offset) ? \ClosedRange<CGFloat>.upperBound : \.lowerBound
            guard let core = line.edges[offset],
                abs(core[keyPath: start] - edge[keyPath: start]) <= 0.01
            else {
                mismatches.append("\(offset) at \(line) instead of \(textKit)")
                continue
            }
        }
    }
    #expect(mismatches.isEmpty, "\(mismatches.joined(separator: "; "))")
}

/// A selection of a range of a paragraph whose indents and tab stops the core and TextKit 2 lay
/// out alike.
struct ParagraphSelectionSample: CustomTestStringConvertible, Sendable {
    let paragraph: ParagraphStyleSample
    let range: Range<Int>

    var testDescription: String { "\(paragraph.name), \(range)" }

    static let all: [ParagraphSelectionSample] = {
        let words = ParagraphStyleSample(
            name: "words after a head indent",
            text: "ab cd ef",
            width: 38,
            headIndent: 12,
            fontName: "CourierNewPSMT",
            pointSize: 10
        )
        var indented = words
        indented.firstLineHeadIndent = 12
        let unbounded = ParagraphStyleSample(
            name: "words at an infinite width",
            text: "ab cd ef",
            width: .infinity,
            headIndent: 12,
            tailIndent: 38,
            fontName: "CourierNewPSMT",
            pointSize: 10
        )
        let list = ParagraphStyleSample(
            name: "a list item",
            text: "•\taaaa bbb",
            width: 75,
            headIndent: 24,
            tabStops: [24]
        )
        let hebrew = ParagraphStyleSample(
            name: "Hebrew between indents",
            text: "שלום עולם מה שלומך היום חברים",
            width: 150,
            direction: .rightToLeft,
            firstLineHeadIndent: 10,
            headIndent: 30,
            tailIndent: -20
        )
        let tabbed = ParagraphStyleSample(
            name: "a right-to-left list item between paragraphs",
            text: "אב\n•\tפריט\nגד",
            direction: .rightToLeft,
            firstLineHeadIndent: 16,
            tailIndent: -16
        )
        let tabs = trailingTabSamples.map { paragraph in
            ParagraphSelectionSample(
                paragraph: paragraph,
                range: 0..<paragraph.text.utf16.prefix { $0 != 0x0A }.count
            )
        }
        let lineFeeds = hangingSamples.compactMap { paragraph in
            Array(paragraph.text.utf16).firstIndex(of: 0x0A).map { offset in
                ParagraphSelectionSample(paragraph: paragraph, range: offset..<offset + 1)
            }
        }
        let lineSeparator = ParagraphStyleSample(
            name: "spaces past a tail indent before a line separator",
            text: "ab       \u{2028}cd",
            width: 50,
            tailIndent: -15,
            fontName: "CourierNewPSMT",
            pointSize: 10
        )
        let paragraphSeparator = ParagraphStyleSample(
            name: "spaces past a tail indent before a paragraph separator",
            text: "ab       \u{2029}cd",
            width: 50,
            tailIndent: -15,
            fontName: "CourierNewPSMT",
            pointSize: 10
        )
        let wrappedSpaces = ParagraphStyleSample(
            name: "spaces past a tail indent before a wrap",
            text: "ab       cd",
            width: 50,
            tailIndent: -15,
            fontName: "CourierNewPSMT",
            pointSize: 10
        )
        let wrappedTab = ParagraphStyleSample(
            name: "a space after a tab past a tail indent before a wrap",
            text: "\t cd",
            width: 60,
            tailIndent: -15,
            tabStops: [70],
            fontName: "CourierNewPSMT",
            pointSize: 10
        )
        return tabs + lineFeeds + [
            ParagraphSelectionSample(paragraph: spaceAfterTabBeforeLineFeed, range: 3..<5),
            ParagraphSelectionSample(paragraph: lineSeparator, range: 8..<10),
            ParagraphSelectionSample(paragraph: lineSeparator, range: 8..<11),
            ParagraphSelectionSample(paragraph: paragraphSeparator, range: 8..<10),
            ParagraphSelectionSample(paragraph: wrappedSpaces, range: 8..<10),
            ParagraphSelectionSample(paragraph: wrappedTab, range: 1..<4),
            ParagraphSelectionSample(paragraph: words, range: 1..<7),
            ParagraphSelectionSample(paragraph: words, range: 3..<7),
            ParagraphSelectionSample(paragraph: indented, range: 0..<8),
            ParagraphSelectionSample(paragraph: unbounded, range: 1..<7),
            ParagraphSelectionSample(paragraph: list, range: 2..<10),
            ParagraphSelectionSample(paragraph: hebrew, range: 2..<29),
            ParagraphSelectionSample(paragraph: tabbed, range: 0..<9),
            ParagraphSelectionSample(paragraph: ParagraphStyleSample.all[0], range: 5..<60),
        ]
    }()
}

/// The left and right edges of a selection rectangle.
private typealias Edges = ClosedRange<CGFloat>

/// Returns the stretches that the rectangles cover on each line, from top to bottom and from left
/// to right, with rectangles that touch on a line joined into one.
///
/// TextKit 2 can give the part of a selection past a line feed a rectangle of its own where the
/// core extends the rectangle beside it, as it did on a right-to-left line in the iOS 27.2
/// simulator (2026-12-19), so only the covered stretches are compared.
private func coveredEdges(_ rects: [CGRect]) -> [Edges] {
    var joined: [CGRect] = []
    for rect in rects.sorted(by: { ($0.minY, $0.minX) < ($1.minY, $1.minX) }) {
        if let last = joined.last, abs(last.minY - rect.minY) < 0.5,
            rect.minX <= last.maxX + 0.01
        {
            joined[joined.count - 1] = last.union(rect)
        } else {
            joined.append(rect)
        }
    }
    return joined.map { $0.minX...$0.maxX }
}

/// Returns the stretches that TextKit 2 covers on each line in a selection of the sample's range,
/// as ``coveredEdges(_:)`` gives them.
private func textKitSelection(_ sample: ParagraphSelectionSample, font: UIFont) -> [Edges] {
    let paragraph = sample.paragraph
    let storage = NSTextContentStorage()
    let layoutManager = NSTextLayoutManager()
    storage.addTextLayoutManager(layoutManager)
    let container = NSTextContainer(size: CGSize(width: paragraph.width, height: 0))
    container.lineFragmentPadding = 0
    layoutManager.textContainer = container
    storage.attributedString = NSAttributedString(
        string: paragraph.text,
        attributes: [.font: font, .paragraphStyle: paragraph.paragraphStyle]
    )
    layoutManager.ensureLayout(for: layoutManager.documentRange)
    let start = layoutManager.documentRange.location
    guard let location = storage.location(start, offsetBy: sample.range.lowerBound),
        let end = storage.location(start, offsetBy: sample.range.upperBound),
        let range = NSTextRange(location: location, end: end)
    else {
        return []
    }
    var rects: [CGRect] = []
    layoutManager.enumerateTextSegments(in: range, type: .selection, options: []) { _, rect, _, _ in
        rects.append(rect)
        return true
    }
    return coveredEdges(rects)
}

/// Compares the stretch that a selection covers on each line it spans, which TextKit 2 runs to the
/// edges of a finite width on every line between the selection's start and end.
@Test(
    "A selection covers each line where TextKit 2 does under indents",
    arguments: ParagraphSelectionSample.all
)
func selectionsCoverLinesAsTextKitDoes(sample: ParagraphSelectionSample) throws {
    let font = try #require(sample.paragraph.font)
    let expected = textKitSelection(sample, font: font)
    let state = try CoreFontState()
    let instance = try state.add(font)
    let displayList = try state.displayList(
        for: sample.paragraph.text,
        runs: [
            CoreFontState.StyleRun(
                range: 0..<sample.paragraph.text.utf8.count,
                fontInstance: instance,
                textStyle: 0
            )
        ],
        style: sample.paragraph.coreStyle
    )
    let rects = try displayList.selectionRects(for: sample.range, in: .infinite)
    let edges = coveredEdges(rects.map(\.rect))
    #expect(edges.count == expected.count, "\(edges) instead of \(expected)")
    let matches = zip(edges, expected).allSatisfy { core, textKit in
        abs(core.lowerBound - textKit.lowerBound) <= 0.01
            && abs(core.upperBound - textKit.upperBound) <= 0.01
    }
    #expect(matches, "\(edges) instead of \(expected)")
}

/// Left-to-right paragraphs whose lines end in whitespace or a tab that reaches past a tail
/// indent, where TextKit 2 puts the carets at the end of the line's box.
private let hangingSamples: [ParagraphStyleSample] =
    [
        ParagraphStyleSample(
            name: "a space past a tail indent",
            text: "abc def",
            width: 50,
            tailIndent: -20
        ),
        ParagraphStyleSample(
            name: "a space past a tail indent from the start edge",
            text: "abc def",
            width: 50,
            tailIndent: 30
        ),
        ParagraphStyleSample(
            name: "a space past a tail indent at an infinite width",
            text: "abc def",
            width: .infinity,
            tailIndent: 30
        ),
        ParagraphStyleSample(
            name: "spaces that end the text after a first-line indent",
            text: "abcdef     ",
            width: 80,
            firstLineHeadIndent: 5,
            tailIndent: -16
        ),
        ParagraphStyleSample(
            name: "spaces in Courier New",
            text: "abcdef   g",
            width: 100,
            tailIndent: -60,
            fontName: "CourierNewPSMT",
            pointSize: 10
        ),
        ParagraphStyleSample(
            name: "spaces past the tail indent and short of the width",
            text: "a          b",
            width: 60,
            tailIndent: -30
        ),
        ParagraphStyleSample(
            name: "spaces past a tail indent before a line feed",
            text: "ab       \ncd",
            width: 60,
            tailIndent: -15,
            fontName: "CourierNewPSMT",
            pointSize: 10
        ),
    ] + trailingTabSamples

/// Paragraphs whose first line ends in a tab to a stop past a tail indent, which TextKit 2 keeps
/// at its stop for the selection while it puts the carets at the end of the line's box.
private let trailingTabSamples: [ParagraphStyleSample] = [
    ParagraphStyleSample(
        name: "a tab to a stop past a tail indent",
        text: "ab\t",
        width: 60,
        headIndent: 10,
        tailIndent: -15,
        tabStops: [55],
        fontName: "CourierNewPSMT",
        pointSize: 10
    ),
    ParagraphStyleSample(
        name: "a tab to a stop past the width",
        text: "ab\t",
        width: 60,
        tailIndent: -15,
        tabStops: [70],
        fontName: "CourierNewPSMT",
        pointSize: 10
    ),
    ParagraphStyleSample(
        name: "a tab to a default stop past a tail indent",
        text: "abcd\t",
        width: 70,
        tailIndent: -20,
        fontName: "HelveticaNeue"
    ),
    ParagraphStyleSample(
        name: "a space after a tab",
        text: "abcd\t ",
        width: 70,
        tailIndent: -20,
        fontName: "HelveticaNeue"
    ),
    ParagraphStyleSample(
        name: "a tab past a tail indent before a line feed",
        text: "ab\t\ncd",
        width: 60,
        tailIndent: -15,
        tabStops: [55],
        fontName: "CourierNewPSMT",
        pointSize: 10
    ),
    ParagraphStyleSample(
        name: "a tab to a stop past the width before a line feed",
        text: "ab\t\ncd",
        width: 60,
        tailIndent: -15,
        tabStops: [70],
        fontName: "CourierNewPSMT",
        pointSize: 10
    ),
    spaceAfterTabBeforeLineFeed,
    ParagraphStyleSample(
        name: "a no-break space between tabs past a tail indent",
        text: "ab\t\u{A0}\t",
        width: 50,
        tailIndent: -15,
        tabStops: [40, 48],
        fontName: "CourierNewPSMT",
        pointSize: 10
    ),
    ParagraphStyleSample(
        name: "two tabs past a tail indent",
        text: "a\t\t",
        width: 60,
        tailIndent: -15,
        tabStops: [30, 55],
        fontName: "CourierNewPSMT",
        pointSize: 10
    ),
]

/// A paragraph whose first line ends in a tab past a tail indent and a space that hangs after it,
/// before a line feed.
private let spaceAfterTabBeforeLineFeed = ParagraphStyleSample(
    name: "a space after a tab before a line feed",
    text: "ab\t \ncd",
    width: 50,
    tailIndent: -15,
    tabStops: [55],
    fontName: "CourierNewPSMT",
    pointSize: 10
)

/// Returns the carets that TextKit 2 places on every line of the sample, with x measured from the
/// text container's left edge.
///
/// TextKit reports the leading and the trailing edge of each grapheme cluster that it finds. The
/// leading edge at a cluster's start is the downstream caret of that offset, and the trailing
/// edge is the upstream caret of the offset where the cluster ends, or the downstream caret at
/// the end of the text. A line's last cluster ends before the line feed or other character that
/// ends the line, because TextKit gives that character no edges.
private func textKitCarets(
    _ sample: ParagraphStyleSample,
    font: UIFont
) -> [(x: CGFloat, position: CoreDisplayList.TextPosition)] {
    let storage = NSTextContentStorage()
    let layoutManager = NSTextLayoutManager()
    storage.addTextLayoutManager(layoutManager)
    let container = NSTextContainer(size: CGSize(width: sample.width, height: 0))
    container.lineFragmentPadding = 0
    layoutManager.textContainer = container
    storage.attributedString = NSAttributedString(
        string: sample.text,
        attributes: [.font: font, .paragraphStyle: sample.paragraphStyle]
    )
    layoutManager.ensureLayout(for: layoutManager.documentRange)
    let start = layoutManager.documentRange.location
    let units = Array(sample.text.utf16)
    let length = units.count
    let lineBreaks: Set<UInt16> = [0x0A, 0x0C, 0x0D, 0x85, 0x2028, 0x2029]
    var carets: [(x: CGFloat, position: CoreDisplayList.TextPosition)] = []
    layoutManager.enumerateTextLayoutFragments(from: start, options: [.ensuresLayout]) { fragment in
        let base = storage.offset(from: start, to: fragment.rangeInElement.location)
        for line in fragment.textLineFragments {
            let lineStart = base + line.characterRange.location
            var lineEnd = lineStart + line.characterRange.length
            while lineEnd > lineStart, lineBreaks.contains(units[lineEnd - 1]) {
                lineEnd -= 1
            }
            guard let location = storage.location(start, offsetBy: lineStart) else {
                continue
            }
            var edges: [(x: CGFloat, offset: Int, isLeading: Bool)] = []
            layoutManager.enumerateCaretOffsetsInLineFragment(at: location) {
                x,
                edge,
                isLeading,
                _ in
                edges.append((x, storage.offset(from: start, to: edge), isLeading))
            }
            let starts = Set(edges.map(\.offset)).sorted()
            for edge in edges {
                if edge.isLeading {
                    carets.append((edge.x, .init(offset: edge.offset)))
                    continue
                }
                let end = starts.first { $0 > edge.offset } ?? lineEnd
                let affinity: CoreDisplayList.Affinity = end == length ? .downstream : .upstream
                carets.append((edge.x, .init(offset: end, affinity: affinity)))
            }
        }
        return true
    }
    return carets
}

/// Compares every caret on every line, because whitespace that hangs past the end of a line's
/// box puts its carets there, while its selection runs on toward the width.
@Test("Each caret lies where TextKit 2 puts it past a tail indent", arguments: hangingSamples)
func caretsPastATailIndentLieWhereTextKitPutsThem(sample: ParagraphStyleSample) throws {
    let font = try #require(sample.font)
    let state = try CoreFontState()
    let instance = try state.add(font)
    let displayList = try state.displayList(
        for: sample.text,
        runs: [
            CoreFontState.StyleRun(
                range: 0..<sample.text.utf8.count,
                fontInstance: instance,
                textStyle: 0
            )
        ],
        style: sample.coreStyle
    )
    let carets = textKitCarets(sample, font: font)
    #expect(!carets.isEmpty)
    var mismatches: [String] = []
    for caret in carets {
        let x = try displayList.caretRect(for: caret.position).minX
        if abs(x - caret.x) > 0.01 {
            mismatches.append(
                "\(caret.position.offset) \(caret.position.affinity) at \(x) instead of \(caret.x)"
            )
        }
    }
    #expect(mismatches.isEmpty, "\(mismatches.joined(separator: ", "))")
}
