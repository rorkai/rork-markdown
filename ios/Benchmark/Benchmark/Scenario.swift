import Foundation

/// One run of the benchmark.
struct Scenario {
    /// What a run streams or scrolls through.
    enum Kind: String, CaseIterable {
        /// Streams the last part of a 318 KB reply after 20 short messages, following the end.
        case streamLong = "stream-long"

        /// Streams a reply that holds a code block of 400 lines, or of the lines that
        /// `-code-lines` sets.
        case streamCode = "stream-code"

        /// Streams the same reply as `stream-long` as text into Markdown views in a SwiftUI
        /// scroll view, through the core parser.
        case streamLongSwiftUI = "stream-long-swiftui"

        /// Streams the last part of a reply that is one code block of about 1 MB, after 20 short
        /// messages.
        case streamLongCode = "stream-long-code"

        /// Streams the last part of a reply that is one HTML block of about 64 KB, after 20 short
        /// messages.
        case streamLongHTML = "stream-long-html"

        /// Streams Japanese and Burmese paragraphs.
        case streamScripts = "stream-scripts"

        /// Streams a table of 50 rows and 8 columns.
        case streamTable = "stream-table"

        /// Scrolls down and back up through a conversation of 200 finished messages, laid out
        /// in the background before scrolling starts, the way an app lays out a conversation as
        /// it loads.
        case scrollTranscript = "scroll-transcript"

        /// Scrolls through the same conversation right after creating the documents of its
        /// messages, so they lay out off the main thread while the run measures. A row that the
        /// collection view prefetches lays out its first screen on the main actor.
        case scrollTranscriptCold = "scroll-transcript-cold"

        /// Flings through the conversation of `scroll-transcript`, laid out the same way. Each
        /// fling starts at ``Scenario/flingSpeed`` and slows down as a scroll view with the normal
        /// deceleration rate slows a fling. The next fling starts once one slows below
        /// ``Scenario/flingEndSpeed``. Flings go down to the end of the conversation, then up to
        /// its top, and turn at each end until the run's time is over.
        case flingTranscript = "fling-transcript"

        /// Flings through the first 40 messages of `scroll-transcript` with a long reply after the
        /// 14th and the 28th, and turns each fling around while it is still fast. A fling toward
        /// the end that the run works toward starts at ``Scenario/flingSpeed``, and a fling back
        /// starts at ``Scenario/reversalSpeed``. Each turns once it slows below
        /// ``Scenario/reversalTurnSpeed``. Reaching an end makes the other end the one that the
        /// run works toward.
        case flingReversal = "fling-reversal"

        /// Scrolls down and back up through a finished 318 KB reply.
        case scrollLong = "scroll-long"

        /// Opens the finished reply of `stream-long` below a short question in a SwiftUI scroll
        /// view that keeps showing its end, and measures the three seconds after it opens.
        case openLongSwiftUI = "open-long-swiftui"

        /// Opens a finished reply of about 349 KB of release notes, with a table in each
        /// section and links that the core finds in plain text, the way `open-long-swiftui`
        /// opens its reply.
        case openTablesSwiftUI = "open-tables-swiftui"

        /// Whether the run shows its messages in a SwiftUI scroll view, through the core parser.
        var showsSwiftUI: Bool {
            self == .streamLongSwiftUI || opensReply
        }

        /// Whether the run opens one finished reply instead of streaming or scrolling.
        var opensReply: Bool {
            self == .openLongSwiftUI || self == .openTablesSwiftUI
        }
    }

    var kind: Kind

    /// The longest time in seconds that the run streams or scrolls.
    ///
    /// A run that opens a reply ignores it.
    var seconds: Double

    /// Whether the streamed reply colors its code with a ``BenchmarkHighlighter``.
    var highlightsCode = false

    /// The number of lines in the code block of `stream-code`.
    var codeLines = 400

    /// How the run draws code blocks at the root of its replies, or `nil` for the built-in block.
    var renderer: RendererKind?

    /// Whether the run selects all the text of its last message once the message shows, the way
    /// a reader holds a selection while a reply streams.
    var selectsLastMessage = false

    /// Returns whether every run draws text with Metal, which `-metal 1` turns on.
    ///
    /// The setting holds for the whole launch, because a cell keeps the renderer that its
    /// Markdown view started with.
    static func drawsTextWithMetal(_ arguments: [String]) -> Bool {
        guard let index = arguments.firstIndex(of: "-metal"), index + 1 < arguments.endIndex else {
            return false
        }
        return arguments[index + 1] == "1"
    }

    /// The UTF-16 code units that each streamed update adds, 40 units every 80 ms, about 500
    /// characters per second.
    static let unitsPerUpdate = 40

    /// The time between two streamed updates.
    static let updateInterval: TimeInterval = 0.08

    /// The scrolling speed in points per second.
    static let scrollSpeed: CGFloat = 2_400

    /// The speed in points per second at which each fling of `fling-transcript` starts.
    static let flingSpeed: CGFloat = 10_000

    /// The speed in points per second below which a fling of `fling-transcript` ends.
    static let flingEndSpeed: CGFloat = 100

    /// The speed in points per second at which a fling of `fling-reversal` starts away from the
    /// end that the run works toward.
    static let reversalSpeed: CGFloat = 7_000

    /// The speed in points per second below which `fling-reversal` turns a fling around.
    static let reversalTurnSpeed: CGFloat = 3_000

    /// Reads the runs from launch arguments such as `-scenario stream-code -seconds 20`.
    ///
    /// Without `-scenario`, every kind runs once. `-scenario` takes a comma-separated list.
    /// `-highlight 1` colors the code of the streamed reply, `-code-lines 2000` sets the
    /// length of the code block of `stream-code`, and `-renderer streaming` draws code blocks
    /// with a renderer of the kind that ``RendererKind`` names. `-select 1` selects all the text
    /// of the last message once it shows. The SwiftUI transcript always draws the built-in block
    /// and holds no selection, so its runs have neither.
    static func parse(_ arguments: [String]) -> [Scenario] {
        var seconds = 30.0
        var highlightsCode = false
        var codeLines = 400
        var renderer: RendererKind?
        var selectsLastMessage = false
        var kinds = Kind.allCases
        var index = arguments.startIndex
        while index + 1 < arguments.endIndex {
            switch arguments[index] {
            case "-seconds":
                seconds = Double(arguments[index + 1]) ?? seconds
            case "-highlight":
                highlightsCode = arguments[index + 1] == "1"
            case "-code-lines":
                codeLines = Int(arguments[index + 1]) ?? codeLines
            case "-renderer":
                renderer = RendererKind(rawValue: arguments[index + 1])
            case "-select":
                selectsLastMessage = arguments[index + 1] == "1"
            case "-scenario":
                kinds = arguments[index + 1].split(separator: ",").compactMap {
                    Kind(rawValue: String($0))
                }
            default:
                break
            }
            index += 1
        }
        return kinds.map {
            Scenario(
                kind: $0,
                seconds: seconds,
                highlightsCode: highlightsCode,
                codeLines: codeLines,
                renderer: $0.showsSwiftUI ? nil : renderer,
                selectsLastMessage: !$0.showsSwiftUI && selectsLastMessage
            )
        }
    }
}
