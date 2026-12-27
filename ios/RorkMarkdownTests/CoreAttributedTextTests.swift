import CoreText
import Foundation
import RorkMarkdown
import Testing
import UIKit

@Test(
    "A style run never starts inside a grapheme cluster, even when a segment ends inside one",
    arguments: [
        ("a", "\u{301} after"),
        ("e", "\u{323}\u{302}"),
        ("\u{1100}", "\u{1161}\u{11A8}"),
        ("\u{1F469}", "\u{200D}\u{1F4BB}"),
        ("\u{1F1EF}", "\u{1F1F5}"),
        ("\u{1F44B}", "\u{1F3FD}"),
        ("1", "\u{FE0F}\u{20E3}"),
        ("\u{645}\u{6CC}", "\u{200C}\u{62E}\u{648}\u{627}\u{647}\u{6CC}\u{645}"),
        ("\u{1B13}\u{1B44}", "\u{1B31}"),
        ("\u{11107}\u{11133}", "\u{11107}\u{1112C}"),
    ]
)
func styleRunsKeepClustersWhole(styled: String, rest: String) throws {
    for inline in ["[\(styled)](https://example.com)", "**\(styled)**", "`\(styled)`"] {
        let document = TestDocument(markdown: inline + rest)
        let text = try ElementString(
            element: document.elements[0],
            style: TextSize.standard.style,
            width: LayoutSample.width
        )
        let boundaries = GraphemeClusterBoundaries(of: text.string.string)
        var splits: [Int] = []
        text.string.enumerateAttributes(in: NSRange(location: 0, length: text.string.length)) {
            _,
            run,
            _ in
            if !boundaries.contains(run.location) {
                splits.append(run.location)
            }
        }
        #expect(splits.isEmpty, "\(inline) starts a style run inside a cluster at \(splits).")
    }
}

@Test(
    "An item whose first block is a list, alone or in a quote, keeps its marker before the list's",
    arguments: [false, true]
)
func itemMarkerBeforeNestedList(isQuoted: Bool) throws {
    let child: [TestBlock] = [.paragraph([.text("child")])]
    var nested = TestBlock.list(TestList(items: [(task: nil, blocks: child), (nil, child)]))
    if isQuoted {
        nested = .quote([nested])
    }
    let document = TestDocument([.list(TestList(items: [(task: nil, blocks: [nested])]))])
    let style = TextSize.standard.style
    let text = try ElementString(
        element: document.elements[0],
        style: style,
        width: LayoutSample.width
    )
    let lines = text.string.string.components(separatedBy: "\n")
    #expect(lines == ["•\t◦\tchild", "◦\tchild"])
    let paragraph = try #require(
        text.string.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle
    )
    let list = style.lists[level: 1, isOrdered: false]
    let listIndent = style.listIndent
    let nestedMarker = try #require(paragraph.tabStops.first).location
    #expect(paragraph.firstLineHeadIndent > 0)
    #expect(paragraph.firstLineHeadIndent < listIndent - list.markerSpacing)
    #expect(nestedMarker > listIndent + (isQuoted ? style.quoteIndent : 0))
    #expect(paragraph.headIndent == 2 * listIndent + (isQuoted ? style.quoteIndent : 0))
}

@Test(
    "An item whose first block is a quote keeps its marker left of the quote's rule",
    arguments: [false, true]
)
func itemMarkerBeforeQuote(isNested: Bool) throws {
    func markers(before text: TestBlock) throws -> [CGFloat] {
        var block = TestBlock.list(TestList(items: [(task: nil, blocks: [text])]))
        if isNested {
            block = .list(TestList(items: [(task: nil, blocks: [block])]))
        }
        let string = try ElementString(
            element: TestDocument([block]).elements[0],
            style: TextSize.standard.style,
            width: LayoutSample.width
        ).string
        let paragraph = try #require(
            string.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle
        )
        return [paragraph.firstLineHeadIndent] + paragraph.tabStops.dropLast().map(\.location)
    }
    let paragraph = TestBlock.paragraph([.text("a")])
    let besideQuote = try markers(before: .quote([paragraph]))
    #expect(besideQuote.count == (isNested ? 2 : 1))
    #expect(try besideQuote == markers(before: paragraph))
}

@Test(
    "The numbers of a list end right before its text, in a quote and in another list too",
    arguments: [false, true],
    [6, 1] as [CGFloat]
)
func numbersEndRightBeforeTheText(isNested: Bool, spacing: CGFloat) throws {
    var style = TextSize.standard.style
    style.body.font = try #require(UIFont(name: "AmericanTypewriter", size: 17))
    style.lists.updateEach { $0.markerSpacing = spacing }
    let item = (task: Bool?.none, blocks: [TestBlock.paragraph([.text("a")])])
    let items = Array(repeating: item, count: 99)
    var block = TestBlock.list(TestList(isOrdered: true, items: items))
    if isNested {
        block = .list(TestList(items: [(nil, [.paragraph([.text("b")]), .quote([block])])]))
    }
    let document = TestDocument([block])
    let strings = try document.elements.map {
        try ElementString(element: $0, style: style, width: LayoutSample.width).string
    }
    var indents: Set<CGFloat> = []
    for number in 1...99 {
        let item = "\(number).\ta"
        let string = try #require(strings.first { $0.string.contains(item) })
        let marker = (string.string as NSString).range(of: item)
        let paragraph = try #require(
            string.attribute(.paragraphStyle, at: marker.location, effectiveRange: nil)
                as? NSParagraphStyle
        )
        let text = string.attributedSubstring(
            from: NSRange(location: marker.location, length: marker.length - 2)
        )
        let line = CTLineCreateWithAttributedString(text as CFAttributedString)
        let width = CGFloat(CTLineGetTypographicBounds(line, nil, nil, nil))
        let space = paragraph.headIndent - paragraph.firstLineHeadIndent - width
        #expect(abs(space - spacing) < 0.01, "\(number) has \(space) points after it.")
        indents.insert(paragraph.headIndent)
    }
    #expect(indents.count == 1, "\(indents)")
}

@Test("The number beside a heading ends right before the heading")
func numberBesideAHeadingEndsRightBeforeIt() throws {
    let style = TextSize.standard.style
    let heading = TestBlock.heading(1, [.text("a")])
    let document = TestDocument([.list(TestList(isOrdered: true, items: [(nil, [heading])]))])
    let string = try ElementString(
        element: document.elements[0],
        style: style,
        width: LayoutSample.width
    ).string
    let paragraph = try #require(
        string.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle
    )
    let marker = string.attributedSubstring(from: NSRange(location: 0, length: 2))
    let line = CTLineCreateWithAttributedString(marker as CFAttributedString)
    let width = CGFloat(CTLineGetTypographicBounds(line, nil, nil, nil))
    let space = paragraph.headIndent - paragraph.firstLineHeadIndent - width
    #expect(marker.string == "1.")
    #expect(abs(space - style.lists[level: 1, isOrdered: true].markerSpacing) < 0.01, "\(space)")
}

@Test("Every three-digit last number indents an ordered list as far, so streamed items line up")
func orderedListIndentKeepsToTheDigitCount() throws {
    var style = TextSize.standard.style
    style.body.font = try #require(UIFont(name: "AmericanTypewriter", size: 17))
    func indent(number: Int) throws -> CGFloat {
        let item = (task: Bool?.none, blocks: [TestBlock.paragraph([.text("a")])])
        let document = TestDocument([.list(TestList(isOrdered: true, start: number, items: [item]))]
        )
        let text = try ElementString(
            element: document.elements[0],
            style: style,
            width: LayoutSample.width
        )
        let paragraph = try #require(
            text.string.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle
        )
        return paragraph.headIndent
    }
    let indents = try Set((100...999).map(indent(number:)))
    #expect(indents.count == 1, "\(indents.sorted())")
}

@Test(
    "An ordered list's indent fits its last marker in a font that shapes digits by their neighbors"
)
func orderedListIndentFitsTheLastMarker() throws {
    var style = TextSize.standard.style
    func elementStrings(of list: TestList, width: CGFloat) throws -> [ElementString] {
        try TestDocument([.list(list)]).elements.map {
            try ElementString(element: $0, style: style, width: width)
        }
    }
    style.body.font = try #require(UIFont(name: "Zapfino", size: 17))
    let child = TestBlock.list(TestList(items: [(nil, [.paragraph([.text("child")])])]))
    let nested = try elementStrings(
        of: TestList(isOrdered: true, start: 20, items: [(nil, [child])]),
        width: LayoutSample.width
    )
    #expect(nested.map(\.string.string) == ["20.\t◦\tchild"])
    style.body.font = try #require(UIFont(name: "Zapfino", size: 32))
    let items = ["a", "b"].map { (task: Bool?.none, blocks: [TestBlock.paragraph([.text($0)])]) }
    let list = TestList(isOrdered: true, start: 399_999, items: items)
    let long = try elementStrings(of: list, width: 1000)
    #expect(long.count == 2)
    for item in long.map(\.string) {
        let marker = (item.string as NSString).range(of: "\t")
        let paragraph = try #require(
            item.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle
        )
        let markerLine = CTLineCreateWithAttributedString(
            item.attributedSubstring(
                from: NSRange(location: 0, length: marker.location)
            ) as CFAttributedString
        )
        let width = CGFloat(CTLineGetTypographicBounds(markerLine, nil, nil, nil))
        #expect(
            width + style.lists[level: 1, isOrdered: true].markerSpacing <= paragraph.headIndent,
            "\(item.string)"
        )
    }
}

@Test("Markers before a nested list keep the room of the last number where indents stop growing")
func outerMarkersKeepTheirRoomUnderTheIndentLimit() throws {
    var style = TextSize.standard.style
    func elementString(of block: TestBlock, width: CGFloat) throws -> ElementString {
        let document = TestDocument([block])
        return try ElementString(
            element: document.elements[0],
            style: style,
            width: width
        )
    }
    style.body.font = try #require(UIFont(name: "AmericanTypewriter", size: 17))
    let bullet = TestBlock.list(TestList(items: [(nil, [.paragraph([.text("x")])])]))
    let ordered = try elementString(
        of: .list(TestList(isOrdered: true, start: 111, items: [(nil, [bullet])])),
        width: 128
    )
    #expect(ordered.string.string == "111.\t◦\tx")
    style.body.font = TextSize.standard.style.body.font
    let doneTask = TestBlock.list(TestList(items: [(true, [.paragraph([.text("x")])])]))
    let numberedTask = try elementString(
        of: .list(TestList(isOrdered: true, items: [(nil, [doneTask])])),
        width: 140
    )
    #expect(numberedTask.string.string == "1.\t\tx")
    style.body.font = try #require(UIFont(name: "Georgia", size: 32))
    let numbered = TestBlock.list(
        TestList(isOrdered: true, items: [(nil, [.paragraph([.text("a")])])])
    )
    let item = try elementString(of: .list(TestList(items: [(nil, [numbered])])), width: 140)
    #expect(item.string.string == "•\t1.\ta", "The bullet keeps its column.")
}

@Test("Markers before a nested list's own keep the font that sized them and never overlap")
func outerMarkersKeepTheirGutterAndFont() throws {
    let style = TextSize.standard.style
    func elementString(
        of blocks: [TestBlock],
        style: LayoutStyle,
        width: CGFloat
    ) throws -> ElementString {
        try ElementString(element: TestDocument(blocks).elements[0], style: style, width: width)
    }
    let task = TestBlock.list(TestList(items: [(task: false, blocks: [.paragraph([.text("a")])])]))
    let middle = TestBlock.list(TestList(items: [(nil, [task])]))
    let outer = TestBlock.list(TestList(items: [(nil, [middle])]))
    let deep = try elementString(of: [outer], style: style, width: 150)
    let paragraph = try #require(
        deep.string.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle
    )
    let columns = [paragraph.firstLineHeadIndent] + paragraph.tabStops.map(\.location)
    let list = style.lists[level: 1, isOrdered: false]
    let room = list.taskBox.side + list.markerSpacing
    let distances = zip(columns, columns.dropFirst()).map { $1 - $0 }
    #expect(distances.count == 3 && distances.allSatisfy { $0 > list.markerSpacing }, "\(columns)")
    #expect(distances.last == room, "\(columns)")
    #expect(columns.last == paragraph.headIndent, "\(columns)")
    var thirds = style
    thirds.lists.updateEach { $0.indent = 74 / 3 }
    let bullet = TestBlock.list(TestList(items: [(nil, [.paragraph([.text("a")])])]))
    let nested = TestBlock.list(TestList(items: [(nil, [bullet])]))
    let exact = try elementString(
        of: [.list(TestList(items: [(nil, [nested])]))],
        style: thirds,
        width: 340
    )
    #expect(exact.string.string == "•\t◦\t▪\u{FE0E}\ta")
    var arial = style
    arial.body.font = try #require(UIFont(name: "ArialMT", size: 24))
    let four = TestBlock.list(TestList(items: [(nil, [nested])]))
    let fallback = try elementString(
        of: [.list(TestList(items: [(nil, [four])]))],
        style: arial,
        width: LayoutSample.width
    )
    #expect(
        fallback.string.string == "•\t◦\t▪\u{FE0E}\t•\ta",
        "The square keeps its place, although Arial draws it in a wider font."
    )
    let heading = TestBlock.list(TestList(items: [(nil, [.heading(1, [.text("Hello")])])]))
    let ordered = try elementString(
        of: [.list(TestList(isOrdered: true, items: [(nil, [heading])]))],
        style: style,
        width: LayoutSample.width
    )
    let number = try #require(
        ordered.string.attribute(.font, at: 0, effectiveRange: nil) as? UIFont
    )
    #expect(number.pointSize == style.body.font.pointSize)
}

@Test(
    "Strong text is heavier than the text around it and emphasized text keeps its weight",
    arguments: [UILegibilityWeight.regular, .bold],
    [nil, 1, 2, 3, 4, 5, 6] as [Int?]
)
func strongAndEmphasizedFaces(legibility: UILegibilityWeight, headingLevel: Int?) throws {
    let inlines: [TestInline] = [
        .text("a"), .strong([.text("b")]), .emphasis([.text("c")]),
        .strong([.emphasis([.text("d")])]), .code("e"), .strong([.code("f")]),
        .emphasis([.code("g")]), .strong([.emphasis([.code("h")])]),
    ]
    let block = headingLevel.map { TestBlock.heading($0, inlines) } ?? .paragraph(inlines)
    let document = TestDocument([block])
    let traits = TextSize.standard.traits.modifyingTraits { $0.legibilityWeight = legibility }
    let text = try ElementString(
        element: document.elements[0],
        style: LayoutStyle.standard(for: traits),
        width: LayoutSample.width
    )
    func font(_ letter: String) throws -> UIFont {
        let location = (text.string.string as NSString).range(of: letter).location
        return try #require(
            text.string.attribute(.font, at: location, effectiveRange: nil) as? UIFont
        )
    }
    func weight(_ font: UIFont) -> Double {
        let tag = NSNumber(value: 0x7767_6874)
        let variation = CTFontCopyVariation(font as CTFont) as? [NSNumber: NSNumber]
        return variation?[tag]?.doubleValue ?? 400
    }
    let black = weight(.systemFont(ofSize: 17, weight: .black))
    for (plain, strong, emphasized, both) in [("a", "b", "c", "d"), ("e", "f", "g", "h")] {
        let plain = try font(plain)
        let strong = try font(strong)
        let emphasized = try font(emphasized)
        let both = try font(both)
        #expect(
            weight(strong) > weight(plain) || weight(plain) >= black,
            "\(strong.fontName) is no heavier than \(plain.fontName)."
        )
        #expect(emphasized.fontDescriptor.symbolicTraits.contains(.traitItalic))
        #expect(
            abs(weight(emphasized) - weight(plain)) < 20,
            "\(emphasized.fontName) has another weight than \(plain.fontName)."
        )
        #expect(both.fontDescriptor.symbolicTraits.contains(.traitItalic))
        #expect(
            abs(weight(both) - weight(strong)) < 20,
            "\(both.fontName) has another weight than \(strong.fontName)."
        )
    }
}
