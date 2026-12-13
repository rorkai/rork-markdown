import Foundation
import RorkMarkdown
import SwiftUI
import Synchronization

/// Colours the keywords and numbers of the benchmark's code and counts its calls.
///
/// The highlighter matches one regular expression over the whole text in each call, the way a
/// simple tokenizer would, so its time grows with the length of the code it receives.
final class BenchmarkHighlighter: MarkdownCodeHighlighter {
    /// The number of calls and the time they took.
    struct Calls: Encodable {
        var count = 0
        var milliseconds: Double = 0
        var longestMilliseconds: Double = 0
    }

    /// The number of lines that a call received and when it returned.
    struct Return {
        var lines: Int
        var time: ContinuousClock.Instant
    }

    private let recorded = Mutex(Calls())
    private let recordedReturns = Mutex<[Return]>([])

    private static let keywords: Set<Substring> = ["else", "func", "guard", "let", "return"]

    /// The calls so far.
    var calls: Calls {
        recorded.withLock { $0 }
    }

    /// The returns of the calls so far, oldest first.
    var returns: [Return] {
        recordedReturns.withLock { $0 }
    }

    func highlights(for code: MarkdownCode) -> [MarkdownCodeHighlight] {
        let start = ContinuousClock.now
        var highlights: [MarkdownCodeHighlight] = []
        for match in code.text.matches(of: #/(?<number>\b\d+\b)|(?<word>\b[A-Za-z_]\w*\b)/#) {
            if match.output.number != nil {
                highlights.append(MarkdownCodeHighlight(range: match.range, color: .indigo))
            } else if let word = match.output.word, Self.keywords.contains(word) {
                highlights.append(MarkdownCodeHighlight(range: match.range, color: .pink))
            }
        }
        let elapsed = ContinuousClock.now - start
        let milliseconds =
            Double(elapsed.components.seconds) * 1_000
            + Double(elapsed.components.attoseconds) / 1_000_000_000_000_000
        recorded.withLock {
            $0.count += 1
            $0.milliseconds += milliseconds
            $0.longestMilliseconds = max($0.longestMilliseconds, milliseconds)
        }
        let lines = code.text.utf8.count { $0 == UInt8(ascii: "\n") } + 1
        recordedReturns.withLock { $0.append(Return(lines: lines, time: ContinuousClock.now)) }
        return highlights
    }

    static func == (lhs: BenchmarkHighlighter, rhs: BenchmarkHighlighter) -> Bool {
        lhs === rhs
    }
}
