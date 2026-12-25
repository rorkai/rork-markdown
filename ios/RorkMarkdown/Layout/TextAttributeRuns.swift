import CRorkMarkdown
import CoreText
import UIKit

/// The attribute runs of a block's text apart from its fonts, read in one pass.
struct TextAttributeRuns {
    /// A stretch of text with the same attributes, which starts where the one before it ends.
    struct Run: Equatable {
        /// The UTF-16 offset where the run ends.
        var end: Int

        /// The index of the text's color in ``TextAttributeRuns/colors``.
        var color: UInt32

        /// The index of the color behind the text, or `RMD_NO_INDEX` without one.
        var background: UInt32

        /// The index of the link in ``TextAttributeRuns/links``, or `RMD_NO_INDEX` outside links.
        var link: UInt32

        var isStruck: Bool
        var isUnderlined: Bool
    }

    /// A link and the UTF-16 range of its text.
    struct Link {
        var range: Range<Int>
        var destination: String
    }

    /// The runs in the order of the text, which differ from their neighbors.
    private(set) var runs: [Run] = []

    /// The colors of the text and behind it, where equal colors are one.
    private(set) var colors: [UIColor] = []

    private(set) var links: [Link] = []

    private var objectIndices: [ObjectIdentifier: UInt32] = [:]
    private var colorIndices: [UIColor: UInt32] = [:]
    private var lastDestination: AnyObject?

    init(of string: NSAttributedString) {
        let text = string as CFAttributedString
        let keys = Keys()
        let length = string.length
        var start = 0
        while start < length {
            var range = CFRange()
            let attributes = CFAttributedStringGetAttributes(text, start, &range)
            let end = range.location + range.length
            add(attributes, under: keys, in: start..<end)
            start = end
        }
    }

    /// The UTF-16 offsets inside the text where an attribute other than the font changes, in order.
    var changes: [Int] { runs.dropLast().map(\.end) }

    /// The keys of the attributes, which a lookup by `NSAttributedString.Key` would bridge each
    /// time.
    private struct Keys {
        let foregroundColor = NSAttributedString.Key.foregroundColor.rawValue as NSString
        let backgroundColor = NSAttributedString.Key.backgroundColor.rawValue as NSString
        let strikethrough = NSAttributedString.Key.strikethroughStyle.rawValue as NSString
        let underline = NSAttributedString.Key.underlineStyle.rawValue as NSString
        let link = NSAttributedString.Key.markdownLinkDestination.rawValue as NSString
    }

    private mutating func add(
        _ attributes: CFDictionary?,
        under keys: Keys,
        in range: Range<Int>
    ) {
        func value(_ key: NSString) -> AnyObject? {
            CFDictionaryGetValue(attributes, Unmanaged.passUnretained(key).toOpaque()).map {
                Unmanaged<AnyObject>.fromOpaque($0).takeUnretainedValue()
            }
        }
        func isDrawn(_ key: NSString) -> Bool {
            (value(key) as? NSNumber)?.intValue ?? 0 != 0
        }
        let background = (value(keys.backgroundColor) as? UIColor).map { index(of: $0) }
        let run = Run(
            end: range.upperBound,
            color: index(of: value(keys.foregroundColor) as? UIColor ?? .black),
            background: background ?? RMD_NO_INDEX,
            link: linkIndex(of: value(keys.link), in: range),
            isStruck: isDrawn(keys.strikethrough),
            isUnderlined: isDrawn(keys.underline)
        )
        if var last = runs.last {
            last.end = run.end
            if last == run {
                runs[runs.count - 1].end = run.end
                return
            }
        }
        runs.append(run)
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
