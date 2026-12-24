package import UIKit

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

    /// The most UTF-16 code units in the text of a block whose colors are kept.
    ///
    /// A lookup reads the text on the main actor. For this many it takes about a millisecond in an
    /// optimized build (iOS 27.2 simulator, 2026-12-24).
    package nonisolated static let maximumCodeLength = 16_384

    /// The code of a block whose colors can be kept.
    package struct Code: Sendable {
        /// The code that the highlighter received.
        package let value: MarkdownCode

        /// The memory in bytes that the text and the runs of its colors take.
        package let byteCount: Int

        /// Measures the code and its colors, which takes time that grows with the number of lines.
        ///
        /// Returns `nil` if the colors have no runs or the text is longer than
        /// ``RecentCodeColors/maximumCodeLength``.
        package init?(_ value: MarkdownCode, colors: CodeColors) {
            guard colors.hasRuns, value.text.utf16.count <= maximumCodeLength else {
                return nil
            }
            self.value = value
            byteCount =
                value.text.utf8.count + (value.language?.utf8.count ?? 0) + colors.byteCount
        }
    }

    private struct Entry {
        let highlighter: CodeHighlighter
        let colors: CodeColors

        /// The memory in bytes that the text and the runs take.
        let byteCount: Int

        /// The value of ``useCount`` when the colors were last kept or found.
        var lastUse: Int
    }

    /// The largest value of ``byteCount``.
    package let byteLimit: Int

    /// The memory in bytes that the texts and the runs of the kept colors take.
    ///
    /// It leaves out the highlighters and the color values, which the app creates and which
    /// blocks share.
    package private(set) var byteCount = 0

    /// The colors of each code, one for each highlighter, by the size of the block.
    ///
    /// The size comes first because it is known without the code.
    private var entries: [CodeSize: [MarkdownCode: [Entry]]] = [:]

    /// The number of times that colors were kept or found.
    private var useCount = 0

    /// Creates an empty store.
    ///
    /// - Parameters:
    ///   - byteLimit: The memory in bytes that the texts and the runs may take.
    ///   - notificationCenter: The center that posts the memory warnings.
    package init(byteLimit: Int, notificationCenter: NotificationCenter = .default) {
        self.byteLimit = byteLimit
        notificationCenter.addObserver(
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
    ///   - size: The size of the block.
    ///   - code: Returns the code. The call evaluates it only if it has colors for a block of the
    ///     same size, so other blocks take no time that grows with their text.
    /// - Returns: The colors, or `nil` if there are none.
    package func colors(
        from highlighter: CodeHighlighter,
        size: CodeSize,
        code: () -> MarkdownCode
    ) -> CodeColors? {
        guard let ofSize = entries.index(forKey: size) else {
            return nil
        }
        guard let ofCode = entries.values[ofSize].index(forKey: code()),
            let index = entries.values[ofSize].values[ofCode].firstIndex(where: {
                $0.highlighter == highlighter
            })
        else {
            return nil
        }
        useCount += 1
        entries.values[ofSize].values[ofCode][index].lastUse = useCount
        return entries.values[ofSize].values[ofCode][index].colors
    }

    /// Keeps the colors of a block whose code is final.
    ///
    /// Colors that alone take more than ``byteLimit`` are not kept.
    ///
    /// - Parameters:
    ///   - colors: The colors of every line of the code.
    ///   - code: The code that the highlighter received.
    ///   - size: The size of the block.
    ///   - highlighter: The highlighter that gave the colors.
    package func keep(
        _ colors: CodeColors,
        of code: Code,
        size: CodeSize,
        from highlighter: CodeHighlighter
    ) {
        guard code.byteCount <= byteLimit else {
            return
        }
        useCount += 1
        let entry = Entry(
            highlighter: highlighter,
            colors: colors,
            byteCount: code.byteCount,
            lastUse: useCount
        )
        var sameCode = entries[size]?[code.value] ?? []
        if let index = sameCode.firstIndex(where: { $0.highlighter == highlighter }) {
            byteCount -= sameCode[index].byteCount
            sameCode[index] = entry
        } else {
            sameCode.append(entry)
        }
        entries[size, default: [:]][code.value] = sameCode
        byteCount += code.byteCount
        if byteCount > byteLimit {
            dropOldest()
        }
    }

    /// Drops the colors used longest ago until the others take at most three quarters of the limit.
    ///
    /// Each call sorts all colors by their last use. The free quarter keeps the next blocks from
    /// doing that again. The colors used last always stay.
    private func dropOldest() {
        let newestFirst = entries.values.flatMap { $0.values.joined() }
            .sorted { $0.lastUse > $1.lastUse }
        var keptBytes = 0
        var oldestKept = useCount
        for entry in newestFirst {
            keptBytes += entry.byteCount
            guard entry.lastUse == useCount || keptBytes <= byteLimit / 4 * 3 else {
                break
            }
            oldestKept = entry.lastUse
            byteCount = keptBytes
        }
        entries = entries.compactMapValues { sameSize in
            let kept = sameSize.compactMapValues { sameCode in
                let kept = sameCode.filter { $0.lastUse >= oldestKept }
                return kept.isEmpty ? nil : kept
            }
            return kept.isEmpty ? nil : kept
        }
    }

    /// Drops all colors.
    @objc package func removeAll() {
        entries = [:]
        byteCount = 0
    }
}
