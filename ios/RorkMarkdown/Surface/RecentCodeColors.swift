import UIKit

/// The colors of finished code that views showed recently.
///
/// A view that leaves the screen can lose its layout and the colors in it. The highlighter runs
/// off the main actor, so when the reader scrolls back, a new view would first show the code
/// without colors. It takes them from here instead and has them in its first frame.
///
/// The colors found for a block belong to the same text, the same language and an equal
/// highlighter. Together with their texts they take at most ``byteLimit`` bytes, and the ones
/// used longest ago go first. A memory warning drops them all.
@MainActor
package final class RecentCodeColors {
    /// The colors that every Markdown view of the app shares.
    package static let shared = RecentCodeColors(byteLimit: 1 << 20)

    private struct Entry {
        let highlighter: CodeHighlighter
        let code: MarkdownCode
        let colors: CodeColors
        let byteCount: Int
    }

    /// The largest value of ``byteCount``.
    package let byteLimit: Int

    /// The memory in bytes that the texts and the runs of the kept colors take.
    ///
    /// It leaves out the highlighters and the color values, which the app creates and which
    /// blocks share.
    package private(set) var byteCount = 0

    /// The colors in the order of their last use, the latest at the end.
    private var entries: [Entry] = []

    /// Creates an empty store.
    ///
    /// - Parameter byteLimit: The memory in bytes that the texts and the runs may take.
    package init(byteLimit: Int) {
        self.byteLimit = byteLimit
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(removeAll),
            name: UIApplication.didReceiveMemoryWarningNotification,
            object: nil
        )
    }

    /// Returns the colors that a highlighter equal to `highlighter` gave the same code.
    ///
    /// - Parameters:
    ///   - highlighter: The highlighter that would color the code.
    ///   - lineCount: The number of lines of the code.
    ///   - code: Returns the code. The call evaluates it only if it has colors from this
    ///     highlighter for some code with as many lines.
    /// - Returns: The colors, or `nil` if there are none.
    package func colors(
        from highlighter: CodeHighlighter,
        lineCount: Int,
        code: () -> MarkdownCode
    ) -> CodeColors? {
        let candidates = entries.indices.filter {
            entries[$0].colors.lines.count == lineCount && entries[$0].highlighter == highlighter
        }
        guard !candidates.isEmpty else {
            return nil
        }
        let code = code()
        guard let index = candidates.last(where: { entries[$0].code == code }) else {
            return nil
        }
        let entry = entries.remove(at: index)
        entries.append(entry)
        return entry.colors
    }

    /// Keeps the colors of a block whose code is final.
    ///
    /// Colors that alone take more than ``byteLimit`` are not kept.
    ///
    /// - Parameters:
    ///   - colors: The colors of every line of the code.
    ///   - code: The code that the highlighter received.
    ///   - highlighter: The highlighter that gave the colors.
    package func keep(
        _ colors: CodeColors,
        of code: MarkdownCode,
        from highlighter: CodeHighlighter
    ) {
        if let index = entries.lastIndex(where: {
            $0.code == code && $0.highlighter == highlighter
        }) {
            byteCount -= entries.remove(at: index).byteCount
        }
        let size = code.text.utf8.count + (code.language?.utf8.count ?? 0) + colors.byteCount
        guard size <= byteLimit else {
            return
        }
        entries.append(
            Entry(highlighter: highlighter, code: code, colors: colors, byteCount: size)
        )
        byteCount += size
        var dropped = 0
        while byteCount > byteLimit {
            byteCount -= entries[dropped].byteCount
            dropped += 1
        }
        entries.removeFirst(dropped)
    }

    /// Drops all colors.
    @objc package func removeAll() {
        entries = []
        byteCount = 0
    }
}
