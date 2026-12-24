import CoreText
import SwiftUI
package import UIKit

extension NSAttributedString.Key {
    /// The destination of a link, with its backslash escapes and character references resolved.
    ///
    /// A link whose destination is empty has none, because its address still arrives or there is
    /// nothing that it could open. It keeps the look of a link.
    ///
    /// Links use this key instead of `.link`. The layout manager draws text under `.link` with its
    /// own link rendering attributes, which would hide the style's color.
    static let markdownLinkDestination = NSAttributedString.Key("MarkdownLinkDestination")
}

/// A quote inside a block, with the text it holds.
struct QuoteSpan {
    /// The UTF-16 range of the quote's text in ``BlockText/string``.
    var range: NSRange

    /// The distance in points from the block's leading edge to the quote's rule.
    var inset: CGFloat

    /// Whether the quote goes on below the text, so that its rule reaches the bottom of the unit.
    var isOpen: Bool
}

/// A heading in a text, whose level VoiceOver reads.
package struct HeadingSpan: Equatable, Sendable {
    /// The UTF-16 range of the heading in ``BlockText/string``.
    package var range: Range<Int>

    /// The level of the heading, from 1 to 6.
    package var level: Int
}

/// The place where the text of another list item starts, or where text goes on after a list.
package struct ListItemStart: Equatable, Sendable {
    /// The UTF-16 offset in ``BlockText/string`` of the first paragraph, which starts with the
    /// item's marker.
    package var location: Int

    /// The number of lists around the item, or `nil` for text that goes on after a list.
    package var level: Int?
}

/// The part of a quote that a text holds, which VoiceOver reads apart from the text around it.
package struct QuotedText: Equatable, Sendable {
    /// The UTF-16 range of the part in ``BlockText/string``.
    package var range: Range<Int>

    /// Whether the quote starts here and not above a card that splits it.
    package var isStart: Bool
}

/// A thematic break, which the layout draws as a rule on a line without other text than the markers
/// of list items that start with the break.
struct ThematicBreakSpan {
    /// The UTF-16 offset in ``BlockText/string`` of the last character on the break's line, a
    /// zero-width space or the tab after a marker.
    var location: Int

    /// The distance in points from the block's leading edge to the rule.
    var inset: CGFloat

    /// The distance in points from the rule to the block's trailing edge.
    var trailingInset: CGFloat

    /// The font of text in the break's place, which tells how far above the baseline to draw the
    /// rule.
    var font: UIFont
}

/// The marker of a list item that the layout draws as a shape.
struct ListMarkerSpan {
    enum Kind {
        /// The box of a task, which a tab holds the place of.
        case taskBox(isChecked: Bool)

        /// A bullet, which the text holds as a character that draws nothing.
        ///
        /// The bounds are those of the shape from the character's origin on the baseline, with the
        /// y axis pointing up.
        case bullet(Bullet, bounds: CGRect)
    }

    /// The UTF-16 range in ``BlockText/string`` of the tab or the character.
    var range: Range<Int>

    /// The font of the item's text, which sizes and places the marker.
    ///
    /// The character can end up in another font, because the layout replaces the font of a
    /// character that the font can't draw.
    var font: UIFont

    var kind: Kind

    /// The look of the item's list.
    var list: ListLevelStyle
}

/// The box of a task in a list, as a copy of the text needs it.
package struct TaskBoxSpan: Sendable {
    /// The UTF-16 offset in ``BlockText/string`` of the tab that holds the box's place.
    package var location: Int

    package var isChecked: Bool

    /// Returns the character that stands for a box in a copy, where other items have their bullet
    /// or number.
    static func character(isChecked: Bool) -> String { isChecked ? "\u{2611}" : "\u{2610}" }
}

/// A formula that the core typesets from its text.
struct FormulaSpan {
    /// The UTF-16 range in ``BlockText/string`` of the formula's text.
    ///
    /// An ``isIsolated`` formula lies between U+2066 and U+2069, or runs from U+2066 to the end of
    /// its paragraph while it is open. Any other is a paragraph of its own.
    var range: NSRange

    /// The offset of the formula's opening delimiter in the reply's source, in UTF-16 code units.
    var identity: UInt32

    /// The source around the formula's text, as ``LaidOutFormula/opening`` and
    /// ``LaidOutFormula/closing`` hold it.
    var delimiters: (opening: String, closing: String)

    /// Whether the formula's closing delimiter has arrived.
    var isClosed: Bool

    var isDisplay: Bool

    /// Whether the formula lies between U+2066 and U+2069, as every inline formula and a display
    /// formula after the marker of a list item do.
    var isIsolated: Bool

    /// The font of the text around the formula, which gives the formula its size and sets the
    /// words of its `\text`.
    var font: UIFont

    /// The font of the formula's source, which shows when the core cannot typeset it.
    var sourceFont: UIFont
}

private final class StyleReference: Sendable {
    let style: LayoutStyle

    init(_ style: LayoutStyle) {
        self.style = style
    }
}

/// The box that takes the place of an image, which the text holds as a U+FFFC.
struct AttachmentSpan {
    /// The UTF-16 offset in ``BlockText/string`` of the attachment's U+FFFC.
    var location: Int

    /// The offset of the image's `!` in the reply's source, in UTF-16 code units.
    var identity: UInt32

    var image: MarkdownImage

    /// The renderer that gave the box its size.
    var renderer: ImageRenderer

    /// The size of the box in points.
    var size: CGSize

    /// How far the box reaches below the baseline in points, or a negative distance to a box that
    /// lies above it.
    var depth: CGFloat
}

/// The text of one block as TextKit lays it out, with what the layout draws around the text.
///
/// Each paragraph, heading, code line and table cell of the block becomes one paragraph of
/// ``string``, and so does each paragraph inside a list item or a quote. A line break inside a
/// paragraph becomes U+2028, so it breaks the line without ending the paragraph.
package struct BlockText {
    /// The text with its fonts, colors, paragraph styles and link destinations.
    package private(set) var string = NSMutableAttributedString()
    private(set) var quotes: [QuoteSpan] = []

    /// The text of each quote, also of those in a unit of markers, which draws no rules.
    private(set) var quotedText: [QuotedText] = []
    private(set) var thematicBreaks: [ThematicBreakSpan] = []

    /// The UTF-16 offsets in ``string`` of the paragraphs that hold only a thematic break.
    var thematicBreakParagraphs: Set<Int> {
        let characters = string.string as NSString
        return Set(
            thematicBreaks.map(\.location).filter { characters.character(at: $0) == 0x200B }
        )
    }
    private(set) var listMarkers: [ListMarkerSpan] = []

    /// The boxes among ``listMarkers``, in the order of the text.
    var taskBoxes: [TaskBoxSpan] {
        listMarkers.compactMap { marker in
            guard case let .taskBox(isChecked) = marker.kind else {
                return nil
            }
            return TaskBoxSpan(location: marker.range.lowerBound, isChecked: isChecked)
        }
    }

    /// The headings in the order of the text.
    private(set) var headings: [HeadingSpan] = []

    /// The places where the text of another list item starts, in the order of the text.
    private(set) var listItemStarts: [ListItemStart] = []

    /// The record of the list item that the last paragraph lies in, or `nil` outside lists.
    private var latestListItem: Int?

    /// The formulas that the core typesets, in the order of the text, or no formulas when TextKit
    /// 2 lays out the text, which then shows their source.
    private(set) var formulas: [FormulaSpan] = []

    /// The boxes that take the places of images, in the order of the text, or no boxes when
    /// TextKit 2 lays out the text, which then shows the alternative text of every image.
    private(set) var attachments: [AttachmentSpan] = []

    /// The space in points that belongs above the first paragraph.
    ///
    /// TextKit lays out the first paragraph at the top of its container, so a unit that starts
    /// inside a loose list leaves this space to whoever stacks the units.
    private(set) var leadingSpacing: CGFloat = 0

    /// The UTF-16 offsets in ``string`` of what each record of the block shows, by the index of the
    /// record, or no elements when the text was built without them.
    ///
    /// The range of a list starts with its first marker, and that of a block inside an item starts
    /// after the item's marker. No range splits a grapheme cluster. A record that shows nothing has
    /// `nil`.
    private(set) var recordRanges: [Range<Int>?] = []

    /// The offsets at which each list marker of a paragraph ends, outermost first, by the offset of
    /// the paragraph.
    ///
    /// It stays empty when the text is built without ``recordRanges``.
    private var markerEnds: [Int: [Int]] = [:]

    private let records: [PatchRecord]
    private let source: SourceSpan

    /// The style, behind a reference to keep this value small.
    ///
    /// The functions that append nested blocks call each other, and a debug build keeps several
    /// copies of this value in the stack frame of each.
    private let styleReference: StyleReference

    private var style: LayoutStyle {
        styleReference.style
    }

    /// The largest distance in points from the block's leading edge to nested text.
    private let maximumIndent: CGFloat

    /// The root's children to build, or `nil` for all of them.
    private let rootChildren: UnitChildren?

    /// What the text leaves out of the lists, items and quotes that a card splits.
    private let cuts: UnitCuts

    /// The colors of the lines of a code block at the root.
    private let codeColors: CodeColors

    /// The index in the whole code block of the first line that this text builds.
    private let firstCodeLine: Int

    /// The core's font state that lays out the text, or `nil` when TextKit 2 lays it out.
    private let fonts: CoreFontState?

    /// The core's font state that measures how far ordered lists indent their items together
    /// with Core Text, or `nil` to measure it with Core Text alone.
    private let gutterFonts: CoreFontState?

    /// The renderer that gives the boxes of images their sizes, or `nil` to show the alternative
    /// text of every image.
    private let imageRenderer: ImageRenderer?

    /// The width in points that the text wraps at.
    private let width: CGFloat

    /// The width in points of the lines of the paragraph that the text appends to.
    private var lineWidth: CGFloat = 0

    /// The images of that paragraph.
    private var paragraphImages = ParagraphImages()

    /// The space around the text of the block's root, which the indents include.
    private var padding = BlockPadding.zero

    /// Builds the text of a block from the reply's source.
    ///
    /// - Parameters:
    ///   - block: The block, whose ranges count UTF-16 code units of `source`.
    ///   - source: The reply's source as UTF-16 code units.
    ///   - style: The fonts, colors and spacing of the text.
    ///   - width: The width in points that the text wraps at. Nested quotes and lists stop
    ///     indenting at half of it, so deeply nested text still has room. A heading or a code
    ///     block at the root wraps inside the left and right space of its padding.
    ///   - children: The positions among the root's children to build, such as the items of a list
    ///     from the third one on, or `nil` for the whole block. Only lists, code, math and HTML
    ///     build part of their children. Items keep their numbers and markers.
    ///   - cuts: What the block lacks of the lists, items and quotes that a card splits. An item
    ///     that starts above the card gets no marker, and the numbers go on from there.
    ///   - inset: The space in points between the left edge of the reply and the block's padding,
    ///     which a code block inside a list or a quote has.
    ///   - codeColors: The colors of the lines of a code block at the root. Code inside a list or
    ///     a quote keeps the color of the code style.
    ///   - firstCodeLine: The index in the whole code block of the first line to build.
    ///   - fonts: The core's font state that lays out the text, or `nil` when TextKit 2 lays it
    ///     out. The marker of an outer item, which has to fit before a nested list's marker, is
    ///     measured with the same engine.
    ///   - gutterFonts: The core's font state that measures how far an ordered list indents its
    ///     items together with Core Text, or `nil` to measure it with Core Text alone. The indent
    ///     fits the wider of the two measures, so that a marker fits whichever engine draws it.
    ///     Every item of a list needs the same choice, so that the items are measured alike.
    ///   - imageRenderer: The renderer that gives the box of each image its size, or `nil` to show
    ///     the alternative text of every image. An image in a table cell always shows its
    ///     alternative text.
    ///   - locatesRecords: Whether to fill ``recordRanges``, which only copying needs.
    package init(
        block: PatchBlock,
        source: SourceSpan,
        style: LayoutStyle,
        width: CGFloat,
        children: UnitChildren? = nil,
        cuts: UnitCuts = UnitCuts(),
        inset: CGFloat = 0,
        codeColors: CodeColors = CodeColors(),
        firstCodeLine: Int = 0,
        fonts: CoreFontState? = nil,
        gutterFonts: CoreFontState? = nil,
        imageRenderer: ImageRenderer? = nil,
        locatesRecords: Bool = false
    ) {
        records = block.records
        recordRanges = locatesRecords ? Array(repeating: nil, count: block.records.count) : []
        self.source = source
        styleReference = StyleReference(style)
        maximumIndent = max(0, width / 2)
        rootChildren = children
        self.cuts = cuts
        self.codeColors = codeColors
        self.firstCodeLine = firstCodeLine
        self.fonts = fonts
        self.gutterFonts = gutterFonts
        self.imageRenderer = fonts == nil ? nil : imageRenderer
        self.width = width
        if let root = records.first {
            var padding = style.blockPadding.value(
                kind: root.kind,
                headingLevel: root.kind == .heading ? Int(root.values.first ?? 1) : nil
            )
            padding.left += inset
            self.padding = padding
            var context = Context(text: style.body, tabInterval: style.tabInterval)
            context.indent = padding.left
            context.trailingIndent = padding.right
            if root.kind == .code {
                context.tabInterval = Self.codeTabInterval(of: style.code.font)
                context.tabStops = (1...Int(Self.maximumPaddedTabStops)).map {
                    NSTextTab(
                        textAlignment: .natural,
                        location: padding.left + CGFloat($0) * context.tabInterval
                    )
                }
            } else if padding.left > 0, style.tabInterval > 0 {
                let stops = min(
                    ((width - padding.left) / style.tabInterval).rounded(.down),
                    Self.maximumPaddedTabStops
                )
                context.tabStops = (1...(stops >= 1 ? Int(stops) : 1)).map {
                    NSTextTab(
                        textAlignment: .natural,
                        location: padding.left + CGFloat($0) * style.tabInterval
                    )
                }
            }
            appendBlock(at: 0, context: context)
        }
        alignRunsToClusters()
        alignRecordsToClusters()
        if cuts.isMarker, cuts.isRightToLeft {
            runMarkersRightToLeft()
        }
        directThematicBreaks()
    }

    /// Returns the style of a paragraph of ``string`` that runs right to left, with its indents and
    /// tab stops mirrored to the other side.
    ///
    /// The styles that this text builds measure indents from the left edge. TextKit keeps the
    /// head indent of a paragraph with natural direction on the left even when the paragraph's
    /// first strong character makes it run right to left, so the markers and text of nested items
    /// would all start at the right edge. An explicit right-to-left direction moves the head
    /// indent to the right, and the block's padding stays on the side it was on. TextKit measures
    /// the tab stops of such a paragraph from where each line starts, plus its tail indent. The
    /// markers sit on the first line, so each stop moves by where that line starts and by the
    /// tail indent.
    ///
    /// - Parameter paragraph: A style that this text gave a paragraph, with natural direction.
    /// - Returns: A copy of the style that runs right to left.
    func rightToLeftStyle(of paragraph: NSParagraphStyle) -> NSParagraphStyle {
        guard let mirrored = paragraph.mutableCopy() as? NSMutableParagraphStyle else {
            return paragraph
        }
        let shift = padding.right - padding.left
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

    /// Runs the markers beside a card right to left, which have no letter that would give them the
    /// direction of the text around the card.
    private mutating func runMarkersRightToLeft() {
        let whole = NSRange(location: 0, length: string.length)
        string.enumerateAttribute(.paragraphStyle, in: whole) { style, range, _ in
            if let style = style as? NSParagraphStyle {
                string.addAttribute(
                    .paragraphStyle,
                    value: rightToLeftStyle(of: style),
                    range: range
                )
            }
        }
    }

    /// Runs thematic breaks right to left where the text around them does, so that their rules
    /// start on the side where the text of the same quote or list item starts.
    ///
    /// The paragraph of a break has no letter that would give it a direction. It takes the
    /// direction of the nearest paragraph with a letter before it, or after it when none comes
    /// before.
    private mutating func directThematicBreaks() {
        guard !thematicBreaks.isEmpty,
            string.string.rangeOfCharacter(from: BlockLayout.rightToLeftCharacters) != nil
        else {
            return
        }
        var breaks = thematicBreaks.map(\.location)[...]
        var isRightToLeft: Bool?
        var undirected: [NSRange] = []
        var mirrored: [NSRange] = []
        string.mutableString.enumerateSubstrings(
            in: NSRange(location: 0, length: string.length),
            options: .byParagraphs
        ) { [string] paragraph, _, range, _ in
            if let location = breaks.first, NSLocationInRange(location, range) {
                breaks.removeFirst()
                switch isRightToLeft {
                case true?: mirrored.append(range)
                case false?: break
                case nil: undirected.append(range)
                }
                return
            }
            let style = string.attribute(.paragraphStyle, at: range.location, effectiveRange: nil)
            guard (style as? NSParagraphStyle)?.baseWritingDirection == .natural,
                let paragraph,
                let direction = Self.runsRightToLeft(paragraph)
            else {
                return
            }
            if direction {
                mirrored += undirected
            }
            undirected = []
            isRightToLeft = direction
        }
        for range in mirrored {
            let style = string.attribute(.paragraphStyle, at: range.location, effectiveRange: nil)
            if let style = style as? NSParagraphStyle, style.baseWritingDirection == .natural {
                string.addAttribute(
                    .paragraphStyle,
                    value: rightToLeftStyle(of: style),
                    range: range
                )
            }
        }
    }

    /// Returns whether the first letter or directional mark of a paragraph outside directional
    /// isolates belongs to right-to-left text, or `nil` without one.
    static func runsRightToLeft(_ paragraph: String) -> Bool? {
        var openIsolates = 0
        return runsRightToLeft(paragraph, openIsolates: &openIsolates)
    }

    /// Finds the direction of a paragraph from its next part, as ``runsRightToLeft(_:)`` does from
    /// all of it.
    ///
    /// - Parameters:
    ///   - part: The next part of the paragraph.
    ///   - openIsolates: The number of isolates that the parts before opened and did not close. The
    ///     call counts those of this part too.
    /// - Returns: Whether the first letter or directional mark of the part outside directional
    ///   isolates belongs to right-to-left text, or `nil` without one.
    static func runsRightToLeft(_ part: String, openIsolates: inout Int) -> Bool? {
        for scalar in part.unicodeScalars {
            switch scalar {
            case "\u{2066}"..."\u{2068}": openIsolates += 1
            case "\u{2069}": openIsolates = max(0, openIsolates - 1)
            case _ where openIsolates > 0: continue
            case "\u{200E}": return false
            case "\u{200F}", "\u{061C}": return true
            default:
                if scalar.properties.isAlphabetic {
                    return BlockLayout.rightToLeftCharacters.contains(scalar)
                }
            }
        }
        return nil
    }

    /// Gives each grapheme cluster that two style runs share the attributes of its first character.
    ///
    /// A segment can end inside a cluster, for example when a link's text is a letter and the
    /// text after the link starts with a combining accent. Without this pass, the accent would sit
    /// outside the link and outside its style. The clusters are those that the core keeps whole,
    /// which ``GraphemeClusterBoundaries`` finds, so that the attributes change where the style runs
    /// of the core's layout change. Finding them takes time that grows with the length of the
    /// text, so the pass finds them only when a run starts next to a character outside ASCII or
    /// between a carriage return and a line feed. Every other place between two ASCII characters
    /// ends a cluster by UAX #29.
    private mutating func alignRunsToClusters() {
        let units = string.mutableString
        var runStarts: [Int] = []
        var startsBesideOtherCharacters = false
        string.enumerateAttributes(in: NSRange(location: 0, length: string.length)) { _, run, _ in
            guard run.location > 0 else {
                return
            }
            runStarts.append(run.location)
            let before = units.character(at: run.location - 1)
            let after = units.character(at: run.location)
            if before >= 0x80 || after >= 0x80 || (before == 0x0D && after == 0x0A) {
                startsBesideOtherCharacters = true
            }
        }
        guard startsBesideOtherCharacters else {
            return
        }
        let boundaries = GraphemeClusterBoundaries(of: string.string)
        var clusters: [Range<Int>] = []
        for start in runStarts
        where start >= clusters.last?.upperBound ?? 0 && !boundaries.contains(start) {
            clusters.append(boundaries.cluster(containing: start))
        }
        for cluster in clusters {
            string.setAttributes(
                string.attributes(at: cluster.lowerBound, effectiveRange: nil),
                range: NSRange(cluster)
            )
        }
    }

    /// Moves each end of ``recordRanges`` that lies inside a grapheme cluster to the end of the
    /// cluster, which looks like the record that it starts in.
    private mutating func alignRecordsToClusters() {
        let text = string.string
        guard !recordRanges.isEmpty, text.utf8.count > string.length else {
            return
        }
        let boundaries = GraphemeClusterBoundaries(of: text)
        func aligned(_ offset: Int) -> Int {
            boundaries.contains(offset) ? offset : boundaries.cluster(containing: offset).upperBound
        }
        recordRanges = recordRanges.map { range in
            let start = aligned(range?.lowerBound ?? 0)
            let end = aligned(range?.upperBound ?? 0)
            return start < end ? start..<end : nil
        }
    }

    /// Where a block sits and how its first paragraph starts.
    private struct Context {
        var text: TextStyle
        var listLevel = 0

        /// The record of the innermost list item around the block, or `nil` outside lists.
        var listItem: Int?
        var isQuoted = false

        /// The distance in points from the block's leading edge to the text.
        var indent: CGFloat = 0

        /// The distance in points from the block's right edge to the end of each line.
        var trailingIndent: CGFloat = 0

        /// The tab stops of a block whose padding moves its text from the left edge, or `nil` for
        /// a stop at ``indent`` followed by stops every ``tabInterval`` from the left edge.
        var tabStops: [NSTextTab]?

        /// The distance in points between the tab stops after the last of ``tabStops``.
        var tabInterval: CGFloat

        /// Whether the paragraphs run left to right whatever their first strong character, as
        /// lines of code do.
        var isLeftToRight = false

        /// Where the lines of the paragraphs lie in the width.
        var alignment = NSTextAlignment.natural

        var spacingBefore: CGFloat = 0

        /// The marker of the list item whose first paragraph comes next, if any.
        var marker: Marker?

        /// The distance in points from the block's leading edge to the text of the innermost quote,
        /// or 0 outside of quotes.
        var quoteIndent: CGFloat = 0

        /// The markers of enclosing list items that still wait for their first paragraph,
        /// outermost first, because each item's first block is a list, or a quote that starts
        /// with one.
        ///
        /// The first item of the innermost list draws a marker of its own, so these markers come
        /// before it on the same line rather than give their place to it.
        var outerMarkers: [OuterMarker] = []
    }

    /// The marker of an enclosing list item that comes before the marker of a nested list's
    /// first item.
    private struct OuterMarker {
        var marker: Marker

        /// The distance in points from the block's leading edge to where the marker starts.
        var start: CGFloat

        /// The width in points that the marker needs together with the spacing after it.
        var room: CGFloat

        /// The style of the text that the item's list sized its markers for.
        var text: TextStyle
    }

    /// The marker of a list item and its place, behind a reference to keep ``Context`` small.
    ///
    /// Each nested block holds several copies of its context on the stack in a debug build.
    private final class Marker {
        enum Kind {
            case number(String)
            case bullet(Bullet)
            case task(isChecked: Bool)

            /// Returns the shape that the marker draws as, or `nil` for a number.
            ///
            /// - Parameters:
            ///   - list: The look of the item's list.
            ///   - font: The font of the marker, whose own bullet gives a bullet its place.
            ///   - markers: The places of the bullets in the layout style's fonts.
            /// - Returns: The box of a task or the bullet with its bounds.
            func shape(
                in list: ListLevelStyle,
                font: UIFont,
                markers: ListMarkers
            ) -> ListMarkerSpan.Kind? {
                switch self {
                case .number:
                    return nil
                case let .task(isChecked):
                    return .taskBox(isChecked: isChecked)
                case let .bullet(bullet):
                    let disc = markers.discBounds(in: font)
                    return .bullet(
                        bullet,
                        bounds: bullet.bounds(size: list.bulletSize, disc: disc)
                    )
                }
            }
        }

        let kind: Kind

        /// The look of the item's list.
        let list: ListLevelStyle

        /// Whether the marker ends right before the text, as all markers of an ordered list do.
        ///
        /// Those of a bulleted list start at ``start``.
        let endsAtText: Bool

        /// The distance in points from the block's leading edge to where the room for the marker
        /// starts.
        let start: CGFloat

        /// The distance in points from the block's leading edge to the text of the item.
        let textStart: CGFloat

        /// The distance in points from the block's leading edge to the text of the innermost quote
        /// around the list, which the marker never moves past.
        let quoteIndent: CGFloat

        init(
            kind: Kind,
            list: ListLevelStyle,
            endsAtText: Bool,
            start: CGFloat,
            textStart: CGFloat,
            quoteIndent: CGFloat
        ) {
            self.kind = kind
            self.list = list
            self.endsAtText = endsAtText
            self.start = start
            self.textStart = textStart
            self.quoteIndent = quoteIndent
        }
    }

    /// What the inline elements around a run of text change about it.
    private struct Inline {
        var isBold = false
        var isItalic = false
        var isStruck = false
        var isCode = false

        /// Whether the text is that of a table cell, in which `<br>` is the only way to break a
        /// line.
        var isInCell = false
        var destination: String?
    }

    /// Returns the distance between the tab stops of a code block.
    ///
    /// The distance is the width of four spaces in the code's font. Core Text measures it,
    /// because TextKit shapes lines with Core Text.
    private static func codeTabInterval(of font: UIFont) -> CGFloat {
        var character: UniChar = 0x20
        var glyph = CGGlyph()
        guard CTFontGetGlyphsForCharacters(font as CTFont, &character, &glyph, 1) else {
            return font.pointSize * 2
        }
        let advance = CTFontGetAdvancesForGlyphs(font as CTFont, .horizontal, &glyph, nil, 1)
        return advance * 4
    }

    /// The most tab stops that a block with left padding sets, however wide it is.
    ///
    /// A tab past the last of them moves to the next stop of the default interval, which counts
    /// from the left edge.
    static let maximumPaddedTabStops: CGFloat = 64

    /// The depth below the block's root from which records lose their structure.
    ///
    /// The text of a record at this depth or deeper shows as plain text, so that the recursion
    /// over the records stays shallow at any nesting depth.
    static let maximumDepth: UInt16 = 32

    /// Notes in ``recordRanges`` that a record shows the text from an offset to the end of
    /// ``string``.
    private mutating func locate(_ record: Int, from start: Int) {
        if recordRanges.indices.contains(record), start < string.length {
            recordRanges[record] = start..<string.length
        }
    }

    /// The offset at which the text of the next paragraph starts.
    private var nextParagraphStart: Int {
        string.length == 0 ? 0 : string.length + 1
    }

    private mutating func appendBlock(at index: Int, context: Context) {
        let record = records[index]
        let start = nextParagraphStart
        let markerCount = context.outerMarkers.count + (context.marker == nil ? 0 : 1)
        defer {
            locate(index, from: markerEnds[start]?.prefix(markerCount).last ?? start)
        }
        guard record.depth < Self.maximumDepth else {
            appendParagraph(context: context) { text in
                text.append(
                    text.segmentText(of: index),
                    attributes: text.runAttributes(Inline(), context.text)
                )
            }
            return
        }
        switch record.kind {
        case .paragraph:
            appendText(of: index, context: context)
        case .heading:
            let level = Int(record.values.first ?? 1)
            var heading = context
            heading.text = style.heading(level: level)
            if context.isQuoted {
                heading.text.color = context.text.color
            }
            appendText(of: index, context: heading)
            headings.append(HeadingSpan(range: start..<string.length, level: level))
        case .quote:
            appendQuote(at: index, context: context)
        case .list:
            appendList(at: index, context: context)
        case .math where typesetsFormula(at: index):
            appendDisplayFormula(at: index, context: context)
        case .code, .math:
            var code = context
            code.text = style.code
            if records[index].kind == .math {
                code.text.color = mathBlockColor(in: context)
            }
            code.isLeftToRight = true
            appendLines(at: index, context: code)
        case .html:
            appendLines(at: index, context: context)
        case .row:
            appendCell(ofRow: index, context: context)
        case .thematicBreak:
            var line = context
            if index == 0 {
                line.text = style.thematicBreakLine
            }
            appendParagraph(context: line) { _ in }
            thematicBreaks.append(
                ThematicBreakSpan(
                    location: string.length - 1,
                    inset: line.indent,
                    trailingInset: line.trailingIndent,
                    font: line.text.font
                )
            )
        default:
            appendParagraph(context: context) { text in
                text.appendSource(
                    of: record,
                    attributes: text.runAttributes(Inline(), context.text)
                )
            }
        }
    }

    private mutating func appendQuote(at index: Int, context: Context) {
        let inset = context.indent
        var inner = quotedContext(in: context)
        let spacing = quoteParagraphSpacing
        let start = nextParagraphStart
        var isFirst = true
        for child in children(of: index) {
            appendBlock(at: child, context: inner)
            if isFirst {
                inner.marker = nil
                inner.outerMarkers = []
                inner.spacingBefore = spacing
                isFirst = false
            }
        }
        if isFirst {
            appendParagraph(context: inner) { _ in }
        }
        quotedText.append(
            QuotedText(range: start..<string.length, isStart: cuts.containers[index] == nil)
        )
        guard !cuts.isMarker else {
            return
        }
        quotes.append(
            QuoteSpan(
                range: NSRange(location: start, length: string.length - start),
                inset: inset,
                isOpen: cuts.openQuotes.contains(index)
            )
        )
    }

    /// Returns where the text of a quote sits and how it looks.
    private func quotedContext(in context: Context) -> Context {
        var inner = context
        inner.isQuoted = true
        inner.indent = min(context.indent + style.quoteTextIndent, maximumIndent)
        inner.quoteIndent = inner.indent
        inner.text = style.quotedText(in: context.text)
        return inner
    }

    /// The space in points above each block of a quote but the first.
    private var quoteParagraphSpacing: CGFloat {
        style.quoteParagraphSpacing ?? style.paragraphSpacing
    }

    /// Appends the items of a list.
    private mutating func appendList(at index: Int, context: Context) {
        let list = records[index]
        let isLoose = list.flags & 2 != 0
        let items = builtChildren(of: index)
        let level = context.listLevel + 1
        let look = style.lists[level: level, isOrdered: list.isOrderedList]
        let spacing = isLoose ? look.paragraphSpacing ?? style.paragraphSpacing : 0
        let gutter = Self.gutter(
            of: look,
            numbers: list.isOrderedList
                ? ListNumbers(of: list, itemCount: childCount(of: index)) : nil,
            font: context.text.font,
            markers: style.listMarkers,
            fonts: gutterFonts
        )
        for (position, item) in items {
            let start = nextParagraphStart
            defer {
                locate(item, from: start)
            }
            var itemContext = context
            itemContext.outerMarkers = []
            if position == 0, let marker = context.marker {
                let place = place(of: marker, beside: context.text)
                let outer = OuterMarker(
                    marker: marker,
                    start: place.start,
                    room: place.room,
                    text: context.text
                )
                itemContext.outerMarkers = context.outerMarkers + [outer]
            }
            let marker: Marker.Kind
            if records[item].flags & 1 != 0 {
                marker = .task(isChecked: records[item].flags & 2 != 0)
            } else if list.isOrderedList {
                marker = .number(
                    "\(list.lastNumber(itemCount: position + 1))\(list.markerDelimiter)"
                )
            } else {
                marker = .bullet(Bullet(level: level))
            }
            let itemGutter = Self.gutter(
                gutter,
                fitting: marker,
                in: look,
                font: context.text.font,
                markers: style.listMarkers,
                fonts: gutterFonts
            )
            itemContext.listLevel = level
            itemContext.listItem = item
            itemContext.indent = min(context.indent + itemGutter, maximumIndent)
            itemContext.marker =
                cuts.containers[item] == nil
                ? Marker(
                    kind: marker,
                    list: look,
                    endsAtText: list.isOrderedList,
                    start: max(0, min(context.indent, itemContext.indent - itemGutter)),
                    textStart: itemContext.indent,
                    quoteIndent: context.quoteIndent
                )
                : nil
            if position > 0 {
                itemContext.spacingBefore = spacing
            }
            var isFirst = true
            for child in children(of: item) {
                appendBlock(at: child, context: itemContext)
                if isFirst {
                    itemContext.marker = nil
                    itemContext.outerMarkers = []
                    itemContext.spacingBefore = spacing
                    isFirst = false
                }
            }
            if isFirst {
                appendParagraph(context: itemContext) { _ in }
            }
        }
    }

    /// Returns how far a list moves the text of an item, with room for the item's marker.
    ///
    /// The gutter of an ordered list already fits every number.
    ///
    /// - Parameters:
    ///   - gutter: How far the list moves the text of its items, in points.
    ///   - marker: The marker of the item.
    ///   - list: The look of the list.
    ///   - font: The font of the text around the list.
    ///   - markers: The widths of the markers in the layout style's fonts.
    ///   - fonts: The core's font state that measures the marker together with Core Text, or `nil`
    ///     to measure it with Core Text alone.
    /// - Returns: The distance in points.
    private static func gutter(
        _ gutter: CGFloat,
        fitting marker: Marker.Kind,
        in list: ListLevelStyle,
        font: UIFont,
        markers: ListMarkers,
        fonts: CoreFontState?
    ) -> CGFloat {
        guard let shape = marker.shape(in: list, font: font, markers: markers) else {
            return gutter
        }
        return max(
            gutter,
            room(for: shape, in: list, font: font, markers: markers, fonts: fonts)
        )
    }

    /// Returns where the marker of an item starts, and the room that it needs before the text.
    ///
    /// A marker that ends right before the text starts later the narrower it is. Its width is that
    /// in the font of the item's first paragraph, because a heading and a quote draw it in their
    /// own font.
    ///
    /// - Parameters:
    ///   - marker: The marker.
    ///   - text: The style of the item's first paragraph.
    /// - Returns: The distance in points from the block's leading edge to the marker, and the width
    ///   of the marker with the spacing after it.
    private func place(
        of marker: Marker,
        beside text: TextStyle
    ) -> (start: CGFloat, room: CGFloat) {
        let gutter = marker.textStart - marker.start
        guard marker.endsAtText else {
            return (marker.start, gutter)
        }
        let room: CGFloat
        if case let .number(number) = marker.kind {
            let width = Self.width(
                ofMarker: number,
                beside: text.font,
                markers: style.listMarkers,
                fonts: gutterFonts
            )
            room = width + max(1, marker.list.markerSpacing)
        } else {
            room = Self.gutter(
                0,
                fitting: marker.kind,
                in: marker.list,
                font: text.font,
                markers: style.listMarkers,
                fonts: gutterFonts
            )
        }
        return (marker.textStart - min(gutter, room), room)
    }

    /// Returns how far a list moves the text of its items, before the room of an item's marker.
    ///
    /// An ordered list moves it as far as the widest marker with as many digits as its last number
    /// needs, and with at least two, so that streamed items line up.
    ///
    /// - Parameters:
    ///   - list: The look of the list.
    ///   - numbers: The numbers of an ordered list, or `nil` for a list without them.
    ///   - font: The font of the text around the list.
    ///   - markers: The widths of the markers in the layout style's fonts.
    ///   - fonts: The core's font state that measures the numbers together with Core Text, or `nil`
    ///     to measure them with Core Text alone.
    /// - Returns: The distance in points.
    private static func gutter(
        of list: ListLevelStyle,
        numbers: ListNumbers?,
        font: UIFont,
        markers: ListMarkers,
        fonts: CoreFontState?
    ) -> CGFloat {
        guard let numbers else {
            return list.indent
        }
        let font = monospacedDigits(font)
        var widths = markers.widths(
            lastNumber: numbers.last,
            delimiter: numbers.delimiter,
            in: font,
            isMeasuredByCore: false
        ) { glyphPositions(of: $0, font: font, in: nil) }
        if let fonts {
            let core = markers.widths(
                lastNumber: numbers.last,
                delimiter: numbers.delimiter,
                in: font,
                isMeasuredByCore: true
            ) { glyphPositions(of: $0, font: font, in: fonts) }
            widths = (max(widths.widest, core.widest), max(widths.last, core.last))
        }
        let marker = widths.last > widths.widest + columnTolerance ? widths.last : widths.widest
        return max(list.indent, room(for: marker, spacing: max(1, list.markerSpacing)))
    }

    /// Returns how far from the start of a marker's characters the text of its item can start.
    ///
    /// The place is on a whole point past the characters even without spacing, or the tab after
    /// them would skip to the next tab stop.
    ///
    /// - Parameters:
    ///   - width: The width of the characters.
    ///   - spacing: The space after them.
    /// - Returns: The distance in whole points.
    private static func room(for width: CGFloat, spacing: CGFloat) -> CGFloat {
        max((width + spacing).rounded(.up), width.rounded(.down) + 1)
    }

    /// Returns how far from the start of a marker that draws as a shape the text of its item can
    /// start.
    ///
    /// The place is on a whole point past the marker and the spacing after it. It is also past the
    /// character of a bullet, as ``room(for:spacing:)`` finds it.
    ///
    /// - Parameters:
    ///   - shape: The marker.
    ///   - list: The look of the list.
    ///   - font: The font of the text around the list.
    ///   - markers: The widths of the markers in the layout style's fonts.
    ///   - fonts: The core's font state that measures the character together with Core Text, or
    ///     `nil` to measure it with Core Text alone.
    /// - Returns: The distance in whole points.
    private static func room(
        for shape: ListMarkerSpan.Kind,
        in list: ListLevelStyle,
        font: UIFont,
        markers: ListMarkers,
        fonts: CoreFontState?
    ) -> CGFloat {
        let room = (list.room(for: shape) - columnTolerance).rounded(.up)
        guard case let .bullet(bullet, _) = shape else {
            return room
        }
        let width = width(
            ofMarker: bullet.character,
            beside: font,
            markers: markers,
            fonts: fonts
        )
        return max(room, Self.room(for: width, spacing: 0))
    }

    /// Returns the width of a marker's characters beside text in a font.
    ///
    /// - Parameters:
    ///   - marker: The characters of the marker.
    ///   - font: The font of the item's text.
    ///   - markers: The widths of the markers in the layout style's fonts.
    ///   - fonts: The core's font state that measures the characters together with Core Text, or
    ///     `nil` to measure them with Core Text alone.
    /// - Returns: The larger of the measured widths in points.
    private static func width(
        ofMarker marker: String,
        beside font: UIFont,
        markers: ListMarkers,
        fonts: CoreFontState?
    ) -> CGFloat {
        lazy var markerFont = monospacedDigits(font)
        let width = markers.width(of: marker, beside: font, isMeasuredByCore: false) {
            self.width(of: marker, font: markerFont, in: nil)
        }
        guard let fonts else {
            return width
        }
        let core = markers.width(of: marker, beside: font, isMeasuredByCore: true) {
            self.width(of: marker, font: markerFont, in: fonts)
        }
        return max(width, core)
    }

    /// Where a card inside lists and quotes lies, and where the rules of the quotes around it do.
    struct CardInsets: Equatable, Sendable {
        /// The distance in points to the card from the edge of the reply where the lines of its
        /// lists and quotes start.
        var leading: CGFloat = 0

        /// The distances in points from that edge to the rule of each quote, by the index of the
        /// quote's record in the block.
        var quoteRules: [Int: CGFloat] = [:]

        /// Whether that edge is the right one, because the text around the card runs right to left.
        var isRightToLeft = false

        /// The space in points between the left edge of the reply and the card.
        var left: CGFloat { isRightToLeft ? 0 : leading }

        /// The space in points between the card and the right edge of the reply.
        var right: CGFloat { isRightToLeft ? leading : 0 }
    }

    /// Finds where a card inside lists and quotes starts, which is where the text of the innermost
    /// of them starts.
    ///
    /// - Parameters:
    ///   - containers: The list items and quotes around the card, outermost first.
    ///   - isRightToLeft: Whether the text around the card runs right to left.
    ///   - style: The spacing of the lists and quotes.
    ///   - width: The width of the reply in points. The card takes at least half of it.
    ///   - gutterFonts: The core's font state that measures the numbers of lists together with Core
    ///     Text, as the text of the same lists measures them.
    /// - Returns: The space beside the card, and where the rules of the quotes lie.
    static func insets(
        ofCardIn containers: [CardContainer],
        isRightToLeft: Bool,
        style: LayoutStyle,
        width: CGFloat,
        gutterFonts: CoreFontState?
    ) -> CardInsets {
        var insets = CardInsets(isRightToLeft: isRightToLeft)
        var font = style.body.font
        var level = 0
        for container in containers {
            let indent: CGFloat
            switch container {
            case let .quote(record):
                insets.quoteRules[record] = insets.leading
                indent = style.quoteTextIndent
                font = style.quoteFont ?? font
            case let .item(numbers, isTask):
                level += 1
                let list = style.lists[level: level, isOrdered: numbers != nil]
                let gutter = gutter(
                    of: list,
                    numbers: numbers,
                    font: font,
                    markers: style.listMarkers,
                    fonts: gutterFonts
                )
                let marker =
                    isTask
                    ? Marker.Kind.task(isChecked: false)
                    : numbers.map { .number($0.last) } ?? .bullet(Bullet(level: level))
                indent = Self.gutter(
                    gutter,
                    fitting: marker,
                    in: list,
                    font: font,
                    markers: style.listMarkers,
                    fonts: gutterFonts
                )
            }
            insets.leading = min(insets.leading + indent, max(0, width / 2))
        }
        return insets
    }

    /// Returns whether the core typesets a display formula.
    ///
    /// A formula that splits into units is longer than the core typesets, so it shows its source, as
    /// every formula does when TextKit 2 lays out the text.
    private func typesetsFormula(at index: Int) -> Bool {
        fonts != nil && (index > 0 || rootChildren == nil)
    }

    /// Returns the color of a display formula, which is that of the text around it unless the style
    /// gives it one.
    private func mathBlockColor(in context: Context) -> UIColor {
        style.mathBlock.color ?? context.text.color
    }

    /// Appends a display formula as a paragraph of its own.
    ///
    /// One that starts a list item lies after the item's marker, on the same line while it fits
    /// there. Its paragraph has the line height and the direction of an item that starts with an
    /// inline formula.
    private mutating func appendDisplayFormula(at index: Int, context: Context) {
        let record = records[index]
        let formula = TextStyle(
            font: style.mathBlock.font ?? context.text.font,
            color: mathBlockColor(in: context),
            lineHeight: .natural
        )
        let isIsolated = context.marker != nil || !context.outerMarkers.isEmpty
        var paragraph = context
        if !isIsolated {
            paragraph.text = formula
            paragraph.isLeftToRight = true
        }
        let content = segmentText(of: index)
        var source = Self.lines(of: content).drop { $0.allSatisfy(\.isWhitespace) }
            .joined(separator: "\n")
        if isIsolated, !source.isEmpty {
            source = "\u{2066}" + source + (record.isOpenFormula ? "" : "\u{2069}")
        }
        appendParagraph(context: paragraph) { text in
            let start = text.string.length
            text.append(
                source,
                attributes: [
                    .font: formula.font, .foregroundColor: formula.color,
                ]
            )
            let range = NSRange(location: start, length: text.string.length - start)
            guard range.length > 0 else {
                return
            }
            text.formulas.append(
                FormulaSpan(
                    range: range,
                    identity: record.start,
                    delimiters: text.delimiters(ofFormulaAt: index, content: content),
                    isClosed: !record.isOpenFormula,
                    isDisplay: true,
                    isIsolated: isIsolated,
                    font: formula.font,
                    sourceFont: text.style.code.font
                )
            )
        }
    }

    /// Returns the source before and after a formula's text, as ``LaidOutFormula/opening`` and
    /// ``LaidOutFormula/closing`` hold it.
    ///
    /// - Parameters:
    ///   - index: The index of the formula's record.
    ///   - content: The text of the record's segments.
    /// - Returns: The two texts, where that after an open formula is what the core holds back.
    private func delimiters(
        ofFormulaAt index: Int,
        content: String
    ) -> (opening: String, closing: String) {
        let record = records[index]
        let segments = records[(index + 1)..<max(index + 1, index + Int(record.size))]
        let endsLine = content.last?.isNewline == true
        var opening: String
        var closing: String
        var closesOnItsOwnLine = endsLine
        switch record.values.first ?? 0 {
        case 1: (opening, closing) = ("$", "$")
        case 2: (opening, closing) = ("$$", "$$")
        case 3: (opening, closing) = ("\\(", "\\)")
        case 4: (opening, closing) = ("\\[", "\\]")
        default:
            let fence = Self.fence(around: content)
            (opening, closing) = (fence + "math", fence)
            closesOnItsOwnLine = true
        }
        if record.isOpenFormula {
            closing = Self.withoutContainerMarkers(
                sourceText(segments.last?.end ?? record.end, record.end),
                startsLine: endsLine
            )
            closesOnItsOwnLine = endsLine
        }
        if record.kind == .math {
            let gap = segments.first.map { sourceText(record.start, $0.start) } ?? ""
            if gap.contains(where: \.isNewline) {
                opening += "\n"
            }
            for line in Self.lines(of: content).prefix(while: { $0.allSatisfy(\.isWhitespace) }) {
                opening += line + "\n"
            }
            if closesOnItsOwnLine, !closing.isEmpty {
                closing = "\n" + closing
            }
        }
        return (opening, closing)
    }

    /// Returns a formula's source with its delimiters, as a copy of a typeset formula gives it.
    ///
    /// An escaped pipe in a table cell is the `|` that TeX reads.
    private func formulaSource(at index: Int) -> String {
        let record = records[index]
        let content = segmentText(of: index)
        let delimiters = delimiters(ofFormulaAt: index, content: content)
        guard record.kind == .math else {
            let isolated = content.dropFirst()
            let tex = record.isOpenFormula ? isolated : isolated.dropLast()
            return delimiters.opening + tex + delimiters.closing
        }
        let lines = Self.lines(of: content).drop { $0.allSatisfy(\.isWhitespace) }
        return delimiters.opening + lines.joined(separator: "\n") + delimiters.closing
    }

    /// Returns the source that the core holds back at the end of an open formula without the
    /// indents and the `>` markers of its lines.
    ///
    /// The core holds back only an incomplete command, which starts with a backslash.
    private static func withoutContainerMarkers(_ source: String, startsLine: Bool) -> String {
        let lines = source.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
        return lines.enumerated().map { index, line in
            index > 0 || startsLine ? line.drop { " \t>".contains($0) } : line
        }
        .joined(separator: "\n")
    }

    /// Returns a run of backticks that no line of a text can end, because it is longer than every
    /// run in the text.
    private static func fence(around text: String) -> String {
        var longest = 2
        var run = 0
        for unit in text.utf8 {
            run = unit == UInt8(ascii: "`") ? run + 1 : 0
            longest = max(longest, run)
        }
        return String(repeating: "`", count: longest + 1)
    }

    /// Appends each line of a block's segments as its own paragraph.
    ///
    /// A display formula gets its delimiters too, so that a copy of its source is a formula again.
    /// One in a fence shows as the code block that it is without math.
    ///
    /// A block that splits into runs of lines then lays out the same unit by unit as it does
    /// whole.
    private mutating func appendLines(at index: Int, context: Context) {
        var context = context
        var isFirst = true
        var text = ""
        if index == 0, rootChildren != nil {
            let lines = builtChildren(of: index)
            if let first = lines.first?.record, let last = lines.last?.record {
                text = segmentText(in: first..<(last + max(1, Int(records[last].size))))
            }
        } else if records[index].kind == .math, records[index].values.first != 5 {
            text = formulaSource(at: index)
        } else {
            text = segmentText(of: index)
        }
        let colorsLines = index == 0 && records[index].kind == .code
        var colors = ColorCache()
        for (position, line) in Self.lines(of: text).enumerated() {
            appendParagraph(context: context) { text in
                let start = text.string.length
                text.string.append(
                    NSAttributedString(
                        string: line,
                        attributes: text.runAttributes(Inline(), context.text)
                    )
                )
                guard colorsLines,
                    let runs = text.codeColors.lines[safe: text.firstCodeLine + position]
                else {
                    return
                }
                let length = text.string.length - start
                for run in runs {
                    let lower = min(run.range.lowerBound, length)
                    let upper = min(run.range.upperBound, length)
                    guard lower < upper else {
                        continue
                    }
                    text.string.addAttribute(
                        .foregroundColor,
                        value: colors.color(for: run.color),
                        range: NSRange(location: start + lower, length: upper - lower)
                    )
                }
            }
            if isFirst {
                context.marker = nil
                context.outerMarkers = []
                context.spacingBefore = 0
                isFirst = false
            }
        }
    }

    /// Appends the text of a table cell, from a row that holds only the cell.
    ///
    /// Line breaks at the end of the cell are left out, as in a browser. They would add an empty
    /// line, on which TextKit finds the start of the cell for a tap.
    ///
    /// The lines lie at the left edge also in right-to-left text, and ``TableRowLayout`` moves them
    /// to where their column aligns them. The core ignores the alignment.
    private mutating func appendCell(ofRow index: Int, context: Context) {
        var context = context
        context.alignment = .left
        context.text = style.tableText
        var inline = Inline(isInCell: true)
        if records[index].flags & 1 != 0 {
            context.text.color = style.table.headerColor ?? context.text.color
            context.text.font = style.table.headerFont ?? context.text.font
            inline.isBold = style.table.headerFont == nil
        }
        appendParagraph(context: context) { text in
            for cell in text.children(of: index) {
                let start = text.string.length
                text.appendInlines(of: cell, inline: inline, style: context.text)
                text.locate(cell, from: start)
            }
            let afterFormulas =
                text.string.length - (text.formulas.last?.range.upperBound ?? 0)
            let breaks = text.string.string.utf16.reversed().prefix(afterFormulas)
                .prefix { $0 == 0x2028 }.count
            text.string.deleteCharacters(
                in: NSRange(location: text.string.length - breaks, length: breaks)
            )
        }
    }

    /// Appends a list item's marker followed by a tab, or for a task, the tab that holds the
    /// place of its box.
    ///
    /// The layout draws a bullet as a shape, so its character is clear. The character stays in the
    /// text for copying, the selection and VoiceOver.
    private mutating func appendMarker(_ marker: Marker, style text: TextStyle) {
        var attributes = runAttributes(Inline(), text)
        let characters: String
        switch marker.kind {
        case let .number(number):
            attributes[.font] = Self.monospacedDigits(text.font)
            attributes[.foregroundColor] = marker.list.markerColor
            characters = number + "\t"
        case let .bullet(bullet):
            attributes[.font] = Self.monospacedDigits(text.font)
            attributes[.foregroundColor] = UIColor.clear
            characters = bullet.character + "\t"
        case .task:
            characters = "\t"
        }
        let shape = marker.kind.shape(
            in: marker.list,
            font: text.font,
            markers: style.listMarkers
        )
        if let shape {
            listMarkers.append(
                ListMarkerSpan(
                    range: string.length..<(string.length + max(1, characters.utf16.count - 1)),
                    font: text.font,
                    kind: shape,
                    list: marker.list
                )
            )
        }
        string.append(NSAttributedString(string: characters, attributes: attributes))
    }

    /// Returns the outer markers that have room on a first line before the marker that starts at
    /// a given distance, outermost first.
    ///
    /// Each marker sits where its item's marker sits. Indents stop growing at half the width, so in
    /// deep or narrow lists the columns of nested items close up, and markers move left to keep
    /// their room. If they do not all fit, the innermost are left out rather than drawn over the
    /// next one.
    ///
    /// - Parameters:
    ///   - outerMarkers: The markers of the enclosing items, outermost first.
    ///   - start: The distance in points from the block's leading edge to where the paragraph's
    ///     own marker, or its text, starts.
    /// - Returns: The markers that fit, in their order.
    private func fittingOuterMarkers(
        _ outerMarkers: [OuterMarker],
        before start: CGFloat
    ) -> [OuterMarker] {
        for count in stride(from: outerMarkers.count, to: 0, by: -1) {
            var fitting = Array(outerMarkers.prefix(count))
            var next = start
            for index in fitting.indices.reversed() {
                next = min(fitting[index].start, next - fitting[index].room)
                fitting[index].start = next
            }
            let fits = fitting.allSatisfy {
                $0.start >= $0.marker.quoteIndent - Self.columnTolerance
            }
            if fits {
                return fitting
            }
        }
        return []
    }

    /// Appends the text of a paragraph or a heading.
    private mutating func appendText(of index: Int, context: Context) {
        appendParagraph(context: context) { text in
            if text.imageRenderer != nil {
                text.paragraphImages = ParagraphImages(
                    under: index,
                    in: text.records,
                    source: text.source
                )
            }
            text.appendInlines(of: index, inline: Inline(), style: context.text)
        }
    }

    /// Appends one paragraph, ending the paragraph before it, and gives it its paragraph style.
    private mutating func appendParagraph(
        context: Context,
        content: (inout BlockText) -> Void
    ) {
        if string.length > 0 {
            let previous = string.attributes(at: string.length - 1, effectiveRange: nil)
            string.append(NSAttributedString(string: "\n", attributes: previous))
        }
        let start = string.length
        let indent = context.indent
        let spacingBefore = start == 0 ? 0 : context.spacingBefore
        if start == 0 {
            leadingSpacing = context.spacingBefore
        }
        if context.listItem != latestListItem {
            latestListItem = context.listItem
            listItemStarts.append(
                ListItemStart(
                    location: start,
                    level: context.marker == nil ? nil : context.listLevel
                )
            )
        }
        let markerStart =
            context.marker.map { place(of: $0, beside: context.text).start } ?? indent
        let outerMarkers = fittingOuterMarkers(context.outerMarkers, before: markerStart)
        var ends: [Int] = []
        for outer in outerMarkers {
            appendMarker(outer.marker, style: outer.text)
            ends.append(string.length)
        }
        if let marker = context.marker {
            appendMarker(marker, style: context.text)
            ends.append(string.length)
        }
        if !recordRanges.isEmpty {
            markerEnds[start] = ends
        }
        lineWidth = max(1, width - indent - context.trailingIndent)
        content(&self)
        let paragraph = NSMutableParagraphStyle()
        paragraph.headIndent = indent
        paragraph.firstLineHeadIndent = outerMarkers.first?.start ?? markerStart
        paragraph.tailIndent = -context.trailingIndent
        paragraph.tabStops =
            context.tabStops ?? [NSTextTab(textAlignment: .natural, location: indent)]
        if !outerMarkers.isEmpty {
            let starts = outerMarkers.dropFirst().map(\.start) + [markerStart, indent]
            paragraph.tabStops = starts.map { NSTextTab(textAlignment: .natural, location: $0) }
        }
        paragraph.defaultTabInterval = context.tabInterval
        paragraph.paragraphSpacingBefore = spacingBefore
        paragraph.baseWritingDirection = context.isLeftToRight ? .leftToRight : .natural
        paragraph.lineBreakStrategy = .hangulWordPriority
        paragraph.alignment = context.alignment
        Self.applyLineHeight(context.text, to: paragraph)
        let range = NSRange(location: start, length: string.length - start)
        if range.length > 0 {
            string.addAttribute(.paragraphStyle, value: paragraph, range: range)
        } else {
            var attributes = runAttributes(Inline(), context.text)
            attributes[.paragraphStyle] = paragraph
            string.append(NSAttributedString(string: "\u{200B}", attributes: attributes))
        }
    }

    /// Returns the ascent and the descent in points that a box can reach to without making a line of
    /// letters higher.
    ///
    /// Both are rounded down, because the core measures a line with either the exact numbers of its
    /// font or the numbers rounded to whole points, and rounds those of a box up.
    static func reach(of font: UIFont) -> (ascent: CGFloat, descent: CGFloat) {
        (font.ascender.rounded(.down), (-font.descender).rounded(.down))
    }

    /// Returns the distance in points between consecutive baselines of a text style.
    ///
    /// The distance is the one that the style asks for, but never less than the font's natural
    /// distance.
    static func lineDistance(of text: TextStyle) -> CGFloat {
        let font = text.font
        let natural = font.lineHeight + max(0, font.leading)
        return max(natural, text.lineHeight.requestedDistance(for: font) ?? natural)
    }

    /// Sets the space around each line of a paragraph so that consecutive baselines are as far
    /// apart as the text style asks, with half of the added space above the glyphs and half below.
    ///
    /// The natural distance is the font's ascent and descent plus its leading when the leading is
    /// positive. A minimum line height of at least the font's line height keeps every line that
    /// tall, even a line drawn entirely in a fallback font, and drops the negative leading of the
    /// largest text sizes, which would let the glyph boxes of two lines overlap. TextKit adds the
    /// height that the minimum asks for above the glyphs and puts the line spacing below them.
    static func applyLineHeight(_ text: TextStyle, to paragraph: NSMutableParagraphStyle) {
        let font = text.font
        let natural = font.lineHeight + max(0, font.leading)
        let extra = lineDistance(of: text) - natural
        paragraph.minimumLineHeight = font.lineHeight + extra / 2
        paragraph.lineSpacing = extra / 2
    }

    private mutating func appendInlines(of parent: Int, inline: Inline, style text: TextStyle) {
        for child in children(of: parent) {
            let record = records[child]
            let start = string.length
            defer {
                locate(child, from: start)
            }
            var nested = inline
            guard record.depth < Self.maximumDepth || record.size == 1 else {
                append(segmentText(of: child), attributes: runAttributes(inline, text))
                continue
            }
            switch record.kind {
            case .text:
                appendSource(of: record, attributes: runAttributes(inline, text))
            case .replaced:
                append(record.strings.first ?? "", attributes: runAttributes(inline, text))
            case .emphasis:
                nested.isItalic = true
                appendInlines(of: child, inline: nested, style: text)
            case .strong:
                nested.isBold = true
                appendInlines(of: child, inline: nested, style: text)
            case .strikethrough:
                nested.isStruck = true
                appendInlines(of: child, inline: nested, style: text)
            case .codeSpan:
                nested.isCode = true
                appendInlines(of: child, inline: nested, style: text)
            case .link:
                nested.destination = record.strings.first
                appendInlines(of: child, inline: nested, style: text)
            case .inlineHTML where inline.isInCell && Self.isLineBreak(record, in: source):
                append("\n", attributes: runAttributes(inline, text))
            case .image where imageRenderer != nil && !inline.isInCell:
                appendImage(at: child, inline: inline, style: text)
            case .image, .inlineHTML:
                appendInlines(of: child, inline: nested, style: text)
            case .inlineMath:
                appendInlineFormula(at: child, inline: inline, style: text)
            default:
                appendSource(of: record, attributes: runAttributes(inline, text))
            }
        }
    }

    /// Appends an inline formula, or its source when TextKit 2 lays out the text.
    ///
    /// The text from a single `$` that waits stays hidden, until the wait takes too long and the
    /// text shows as any other.
    private mutating func appendInlineFormula(
        at index: Int,
        inline: Inline,
        style text: TextStyle
    ) {
        let record = records[index]
        var attributes = runAttributes(inline, text)
        guard !record.isWaitingFormula else {
            if record.showsWaitingText {
                append(segmentText(of: index), attributes: attributes)
            }
            return
        }
        let color = style.inlineMath.color ?? attributes[.foregroundColor]
        guard fonts != nil else {
            var source = inline
            source.isCode = true
            attributes = runAttributes(source, text)
            attributes[.foregroundColor] = color
            append(formulaSource(at: index), attributes: attributes)
            return
        }
        attributes[.font] = text.font
        attributes[.foregroundColor] = color
        let start = string.length
        let content = segmentText(of: index)
        append(content, attributes: attributes)
        formulas.append(
            FormulaSpan(
                range: NSRange(location: start, length: string.length - start),
                identity: record.start,
                delimiters: delimiters(ofFormulaAt: index, content: content),
                isClosed: !record.isOpenFormula,
                isDisplay: false,
                isIsolated: true,
                font: text.font,
                sourceFont: style.codeSpan.font ?? text.font
            )
        )
    }

    /// Returns whether inline HTML is a `<br>` tag, in any letter case and with or without a slash
    /// at its end.
    static func isLineBreak(_ html: PatchRecord, in source: SourceSpan) -> Bool {
        let tag = source.text(from: html.start, to: html.end).lowercased()
        guard tag.hasPrefix("<br"), tag.hasSuffix(">") else {
            return false
        }
        return ["", "/"].contains(tag.dropFirst(3).dropLast().filter { !$0.isWhitespace })
    }

    /// Appends the U+FFFC that stands for the box of an image, or the alternative text if the
    /// renderer gives the image no size.
    ///
    /// An image whose address has not arrived shows nothing, because the size of its box can depend
    /// on the address.
    ///
    /// A box that is at least as high as a line of letters reaches as far below the baseline as the
    /// font does, so that a line of only an image has no gap below it. A lower box lies in the
    /// middle of the letters.
    ///
    /// No line is drawn through or below the box, where it would cross the image or show in the
    /// gap below it.
    private mutating func appendImage(at index: Int, inline: Inline, style text: TextStyle) {
        guard let imageRenderer, let image = paragraphImages[index] else {
            return
        }
        let (ascent, descent) = Self.reach(of: text.font)
        let lineHeight = ascent + descent
        let context = MarkdownImageContext(
            maximumWidth: lineWidth,
            lineHeight: lineHeight,
            dynamicTypeSize: style.dynamicTypeSize
        )
        guard let size = imageRenderer.size(of: image, in: context) else {
            appendInlines(of: index, inline: inline, style: text)
            return
        }
        var attributes = runAttributes(inline, text)
        attributes[.strikethroughStyle] = nil
        attributes[.underlineStyle] = nil
        attachments.append(
            AttachmentSpan(
                location: string.length,
                identity: records[index].start,
                image: image,
                renderer: imageRenderer,
                size: size,
                depth: descent - max(0, lineHeight - size.height) / 2
            )
        )
        append("\u{FFFC}", attributes: attributes)
    }

    /// Returns the attributes of a run of text inside some inline elements.
    private func runAttributes(
        _ inline: Inline,
        _ text: TextStyle
    ) -> [NSAttributedString.Key: Any] {
        var font = text.font
        var color = text.color
        var attributes: [NSAttributedString.Key: Any] = [:]
        if inline.isCode {
            font = style.codeSpan.font ?? font
            color = style.codeSpan.color ?? color
            if let background = style.codeSpan.background {
                attributes[.backgroundColor] = background
            }
        }
        font = style.faces.face(of: font, isBold: inline.isBold, isItalic: inline.isItalic)
        if inline.isStruck {
            attributes[.strikethroughStyle] = NSUnderlineStyle.single.rawValue
        }
        if let destination = inline.destination {
            if !destination.isEmpty {
                attributes[.markdownLinkDestination] = destination
            }
            color = style.link.color ?? color
            if style.link.isUnderlined {
                attributes[.underlineStyle] = NSUnderlineStyle.single.rawValue
            }
        }
        attributes[.font] = font
        attributes[.foregroundColor] = color
        return attributes
    }

    private mutating func appendSource(
        of record: PatchRecord,
        attributes: [NSAttributedString.Key: Any]
    ) {
        append(sourceText(record.start, record.end), attributes: attributes)
    }

    /// Appends text, turning each line break into U+2028 so that it stays inside the paragraph.
    private mutating func append(_ text: String, attributes: [NSAttributedString.Key: Any]) {
        var text = text
        if text.unicodeScalars.contains(where: Self.breaksLine) {
            text = text.replacingOccurrences(of: "\r\n", with: "\u{2028}")
            text = String(
                String.UnicodeScalarView(
                    text.unicodeScalars.map { Self.breaksLine($0) ? "\u{2028}" : $0 }
                )
            )
        }
        string.append(NSAttributedString(string: text, attributes: attributes))
    }

    /// Splits text at each CRLF, LF or lone CR.
    ///
    /// A line ending at the very end starts no new line.
    static func lines(of text: String) -> [String] {
        var lines: [String] = []
        var line = String.UnicodeScalarView()
        var afterCarriageReturn = false
        var endsWithBreak = false
        for scalar in text.unicodeScalars {
            if scalar == "\n", afterCarriageReturn {
                afterCarriageReturn = false
                continue
            }
            afterCarriageReturn = scalar == "\r"
            endsWithBreak = scalar == "\n" || scalar == "\r"
            if endsWithBreak {
                lines.append(String(line))
                line = String.UnicodeScalarView()
            } else {
                line.append(scalar)
            }
        }
        if !line.isEmpty || !endsWithBreak {
            lines.append(String(line))
        }
        return lines
    }

    static func breaksLine(_ scalar: Unicode.Scalar) -> Bool {
        switch scalar {
        case "\n", "\r", "\u{85}", "\u{2029}":
            true
        default:
            false
        }
    }

    /// Returns the text of every segment under a record, in order.
    private func segmentText(of index: Int) -> String {
        segmentText(in: (index + 1)..<max(index + 1, index + Int(records[index].size)))
    }

    private func segmentText(in range: Range<Int>) -> String {
        source.text(of: records[range.clamped(to: records.indices)])
    }

    private func sourceText(_ start: UInt32, _ end: UInt32) -> String {
        source.text(from: start, to: end)
    }

    /// Returns the children of a record that this text builds, with their positions among all of
    /// the record's children.
    ///
    /// A unit of the root reads only its own children, so laying out a long block unit by unit
    /// takes time that grows with the block, not with its square.
    private func builtChildren(of index: Int) -> [(position: Int, record: Int)] {
        guard let unit = unitChildren(of: index) else {
            return children(of: index).enumerated().map {
                (position: $0.offset, record: $0.element)
            }
        }
        var built: [(position: Int, record: Int)] = []
        let end = min(index + Int(records[index].size), records.count)
        var position = unit.positions.lowerBound
        var record = unit.firstRecord
        while position < unit.positions.upperBound, record < end {
            built.append((position: position, record: record))
            position += 1
            record += max(1, Int(records[record].size))
        }
        return built
    }

    private func childCount(of index: Int) -> Int {
        unitChildren(of: index)?.count ?? children(of: index).count
    }

    /// Returns which children of a record this text builds, or `nil` for all of them.
    private func unitChildren(of index: Int) -> UnitChildren? {
        (index == 0 ? rootChildren : nil) ?? cuts.containers[index]
    }

    /// Returns the positions of a record's children in ``records``.
    private func children(of index: Int) -> [Int] {
        var children: [Int] = []
        let end = index + Int(records[index].size)
        var position = index + 1
        while position < min(end, records.count) {
            children.append(position)
            position += max(1, Int(records[position].size))
        }
        return children
    }

    /// How far in points a marker's column may reach past the start of the next one and still
    /// count as clear of it.
    ///
    /// A column's start plus its gutter can differ in the last bit from the next column's
    /// start, which is that column's indent minus the same gutter.
    private static let columnTolerance: CGFloat = 0.001

    /// Returns the typographic width of a single line of text in the fonts that layout draws it
    /// with.
    ///
    /// Layout replaces the font of each character that the font can't draw, so the text is
    /// measured after the same replacement. The core measures the text when `fonts` is set, and
    /// Core Text measures it otherwise or when the core cannot.
    private static func width(
        of text: String,
        font: UIFont,
        in fonts: CoreFontState?
    ) -> CGFloat {
        glyphPositions(of: text, font: font, in: fonts).width
    }

    /// Returns where a single line of text places the glyph of each of its UTF-16 offsets, as
    /// ``ListMarkers/widths(lastNumber:delimiter:in:isMeasuredByCore:positions:)``
    /// reads them, with the line's typographic width.
    ///
    /// The core lays out the text when `fonts` is set, and Core Text lays it out otherwise or
    /// when the core cannot, after the same replacement of fonts as in ``width(of:font:in:)``.
    private static func glyphPositions(
        of text: String,
        font: UIFont,
        in fonts: CoreFontState?
    ) -> (positions: [CGFloat?], width: CGFloat) {
        if let fonts, let laidOut = try? fonts.glyphPositions(of: text, in: font) {
            return laidOut
        }
        let string = NSMutableAttributedString(string: text, attributes: [.font: font])
        string.fixAttributes(in: NSRange(location: 0, length: string.length))
        let line = CTLineCreateWithAttributedString(string as CFAttributedString)
        var positions = [CGFloat?](repeating: nil, count: string.length)
        for case let run as CTRun in CTLineGetGlyphRuns(line) as NSArray {
            let count = CTRunGetGlyphCount(run)
            var origins = [CGPoint](repeating: .zero, count: count)
            var offsets = [CFIndex](repeating: 0, count: count)
            CTRunGetPositions(run, CFRange(location: 0, length: count), &origins)
            CTRunGetStringIndices(run, CFRange(location: 0, length: count), &offsets)
            for (offset, origin) in zip(offsets, origins) where positions.indices.contains(offset) {
                positions[offset] = min(positions[offset] ?? origin.x, origin.x)
            }
        }
        return (positions, CGFloat(CTLineGetTypographicBounds(line, nil, nil, nil)))
    }

    private static func monospacedDigits(_ font: UIFont) -> UIFont {
        let descriptor = font.fontDescriptor.addingAttributes([
            .featureSettings: [
                [
                    UIFontDescriptor.FeatureKey.type: kNumberSpacingType,
                    UIFontDescriptor.FeatureKey.selector: kMonospacedNumbersSelector,
                ]
            ]
        ])
        return UIFont(descriptor: descriptor, size: font.pointSize)
    }
}

/// The UIKit colors of the SwiftUI colors that a highlighter gave, each converted once.
private struct ColorCache {
    private var colors: [Color: UIColor] = [:]

    mutating func color(for color: Color) -> UIColor {
        if let converted = colors[color] {
            return converted
        }
        let converted = UIColor(color)
        colors[color] = converted
        return converted
    }
}
