package import SwiftUI
import UIKit

/// A code block at the root of a reply that a renderer of the app draws, and where its view goes.
package struct PlacedCustomBlock {
    /// The id of the block.
    package let id: UInt64

    /// A number that no other content of the reply has, which changes when the block gets a new
    /// view, so a host knows when to replace the view it shows.
    package let serial: UInt64

    /// Where the block's view goes, across the reply's width, in points from the top-left corner
    /// of the reply.
    ///
    /// Until the view has a height, it is the area of the built-in block that the reply shows in
    /// its place.
    package let frame: CGRect

    /// What draws the block.
    package let content: CustomBlockContent

    /// Whether the view needs a measurement at the reply's width, before or after an update of
    /// its code.
    package let needsHeight: Bool

    /// Whether the reply shows the view in place of the built-in block.
    package let isShown: Bool

    /// Whether the view shows the block's code as it streams.
    ///
    /// A UIKit view and the view of a streaming renderer do. Such a view shows from its first
    /// frame and changes with each update. A surface feeds and measures it in every layout pass
    /// that needs it.
    package let isLive: Bool

    /// Counts the updates of a streaming block's code, which change at most once in each frame.
    package let revision: UInt64

    /// A height that the view asked for at the reply's width before the reply took it, or `nil`
    /// if the view was not measured ahead at this width.
    package let heightAhead: CGFloat?
}

/// What draws a code block in place of the built-in block.
package enum CustomBlockContent {
    /// A SwiftUI view that the renderer made once for the block.
    case swiftUI(AnyView)

    /// A UIKit view that the renderer makes, which receives the block's code as it arrives.
    case uiKit(CodeBlockRenderer, language: String?)
}

/// What a renderer of the app draws for a code block, and the heights measured for it.
struct CustomBlock {
    let serial: UInt64
    let renderer: CodeBlockRenderer
    let language: String?
    var content: Content

    /// The measured heights of the view, by the widths they were measured at.
    var heights: [CGFloat: CGFloat] = [:]

    /// The height that the reply gives the view, which is the latest measurement, or `nil`
    /// before the first.
    var height: CGFloat?

    /// Heights that the view asked for before the reply took them, by the widths they were
    /// measured at.
    ///
    /// The reply drops them together with ``heights``, and keeps them while no surface holds the
    /// view, so the view is measured once for each width.
    var heightsAhead: [CGFloat: CGFloat] = [:]

    enum Content {
        /// A closed block whose code is being joined off the main actor.
        case awaitingCode

        /// The view of a closed block.
        case closed(AnyView)

        /// The view of a streaming block and the lines it shows.
        case streaming(MarkdownStreamingCode, AnyView, StreamingLines)

        /// A UIKit view that the surface makes and feeds with the block's code.
        case uiKit
    }

    /// The lines of a streaming block that wait to be built or shown.
    struct StreamingLines {
        /// The first line whose text changed since the last build, or `nil` if none did.
        var firstStaleLine: Int? = 0

        /// Whether a build of lines runs off the main actor.
        var isBuilding = false

        /// Built lines that the next frame shows, from the index of the first of them.
        var pending: (first: Int, lines: [MarkdownCodeLine])?
    }

    /// Whether the view shows the block while it streams.
    var isLive: Bool {
        switch content {
        case .streaming, .uiKit:
            true
        case .awaitingCode, .closed:
            false
        }
    }

    /// Whether the block shows a UIKit view, which takes its traits from the view hierarchy rather
    /// than from an environment that the reply holds.
    var showsUIKitView: Bool {
        if case .uiKit = content {
            return true
        }
        return false
    }

    /// The view that a host shows, or `nil` while the code of a closed block is being joined.
    var hostedContent: CustomBlockContent? {
        switch content {
        case .awaitingCode:
            nil
        case .closed(let view), .streaming(_, let view, _):
            .swiftUI(view)
        case .uiKit:
            .uiKit(renderer, language: language)
        }
    }

    /// Returns whether a language is the one the block had when the renderer took it, compared
    /// by Unicode scalars.
    func hasLanguage(_ other: String?) -> Bool {
        guard let language, let other else {
            return language == nil && other == nil
        }
        return language.unicodeScalars.elementsEqual(other.unicodeScalars)
    }
}

/// Runs work on the main actor at the start of the next frame.
@MainActor
final class NextFrame: NSObject {
    /// The schedule that every reply shares unless a test passes its own.
    static let main = NextFrame()

    private var link: CADisplayLink?
    private var actions: [@MainActor () -> Void] = []

    /// Runs an action when the display shows its next frame.
    func schedule(_ action: @escaping @MainActor () -> Void) {
        actions.append(action)
        guard link == nil else {
            return
        }
        let link = CADisplayLink(target: self, selector: #selector(fire))
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    @objc private func fire() {
        link?.invalidate()
        link = nil
        let actions = actions
        self.actions = []
        for action in actions {
            action()
        }
    }
}

/// The code font and color that the lines of a streaming block take.
struct CodeLineStyle: Sendable {
    let font: Font
    let color: Color

    @MainActor
    init(_ style: TextStyle) {
        font = Font(style.font as CTFont)
        color = Color(uiColor: style.color)
    }
}

extension ReplyLayout {
    /// Returns the code of a block's lines joined by line feeds.
    @concurrent
    nonisolated static func joinCode(of units: [LayoutUnit], lineCount: Int) async -> String {
        codeLines(of: units, from: 0, count: lineCount).joined(separator: "\n")
    }

    /// Returns lines of a streaming block with their text in the code style and the colors of the
    /// highlighter.
    ///
    /// - Parameters:
    ///   - units: The block's units from the one that holds the first line.
    ///   - firstUnit: The index of the first of `units` in the block.
    ///   - first: The index of the first line to build.
    ///   - lineCount: The number of lines in the block.
    ///   - colors: The runs of the highlighter for each line, from the block's first line.
    ///   - style: The font and color of the code.
    /// - Returns: The lines from `first` to the end of the block.
    @concurrent
    nonisolated static func makeLines(
        of units: [LayoutUnit],
        firstUnit: Int,
        from first: Int,
        lineCount: Int,
        colors: [[CodeColorRun]],
        style: CodeLineStyle
    ) async -> [MarkdownCodeLine] {
        let unitStart = firstUnit * LayoutUnits.linesPerUnit
        let texts = codeLines(of: units, from: first - unitStart, count: lineCount - unitStart)
        return texts.enumerated().map { offset, text in
            let index = first + offset
            var line = AttributedString(text)
            line.swiftUI.font = style.font
            line.swiftUI.foregroundColor = style.color
            if index < colors.count, !colors[index].isEmpty {
                let starts = characterStarts(of: text)
                for run in colors[index] {
                    if let range = attributedRange(of: run.range, from: starts, in: text, of: line)
                    {
                        line[range].swiftUI.foregroundColor = run.color
                    }
                }
            }
            return MarkdownCodeLine(id: index, text: line)
        }
    }

    /// Returns a run of the lines of units, from an index among their lines.
    private nonisolated static func codeLines(
        of units: [LayoutUnit],
        from first: Int,
        count: Int
    ) -> [String] {
        var lines: [String] = []
        for unit in units where lines.count < count {
            lines.append(contentsOf: unit.codeLines())
        }
        let end = min(lines.count, count)
        let start = min(max(0, first), end)
        return Array(lines[start..<end])
    }

    /// Returns the UTF-16 offset of each character of a line, followed by the line's length.
    private nonisolated static func characterStarts(of text: String) -> [Int] {
        var starts: [Int] = []
        var offset = 0
        for character in text {
            starts.append(offset)
            offset += character.utf16.count
        }
        starts.append(offset)
        return starts
    }

    /// Finds the characters of a line that a highlighter's run colors.
    ///
    /// A character takes the color of the run that covers its first part, as in the built-in
    /// block.
    ///
    /// - Parameters:
    ///   - offsets: The UTF-16 offsets of the run in the line.
    ///   - starts: The UTF-16 offsets of the line's characters, followed by its length.
    ///   - text: The text of the line.
    ///   - line: The attributed line made from `text`.
    /// - Returns: The range of `line` with those characters, or `nil` if the run colors none.
    private nonisolated static func attributedRange(
        of offsets: Range<Int>,
        from starts: [Int],
        in text: String,
        of line: AttributedString
    ) -> Range<AttributedString.Index>? {
        let lowerIndex = starts.partitioningIndex { $0 >= offsets.lowerBound }
        let upperIndex = starts.partitioningIndex { $0 >= offsets.upperBound }
        let utf16 = text.utf16
        guard lowerIndex < starts.count else {
            return nil
        }
        let lower = starts[lowerIndex]
        let upper = upperIndex < starts.count ? starts[upperIndex] : utf16.count
        guard lower < upper,
            let start = AttributedString.Index(
                utf16.index(utf16.startIndex, offsetBy: lower),
                within: line
            ),
            let end = AttributedString.Index(
                utf16.index(utf16.startIndex, offsetBy: upper),
                within: line
            )
        else {
            return nil
        }
        return start..<end
    }
}
