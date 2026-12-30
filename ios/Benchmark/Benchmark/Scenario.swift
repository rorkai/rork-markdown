import Foundation

/// One run of the benchmark.
struct Scenario {
    /// What a run streams or scrolls through.
    enum Kind: String, CaseIterable {
        /// Streams the last part of a 318 KB document after 20 short messages, following the end.
        case streamLong = "stream-long"

        /// Streams a document that holds a code block of 400 lines, or of the lines that
        /// `-code-lines` sets.
        case streamCode = "stream-code"

        /// Streams the same document as `stream-long` as text into Markdown views in a SwiftUI
        /// scroll view, through the core parser.
        case streamLongSwiftUI = "stream-long-swiftui"

        /// Streams the last part of a document that is one code block of about 1 MB, after 20 short
        /// messages.
        case streamLongCode = "stream-long-code"

        /// Streams the last part of a document that is one HTML block of about 64 KB, after 20
        /// short messages.
        case streamLongHTML = "stream-long-html"

        /// Streams Japanese and Burmese paragraphs.
        case streamScripts = "stream-scripts"

        /// Streams a table of 50 rows and 8 columns.
        case streamTable = "stream-table"

        /// Streams a document with 150 formulas, most of them short and in its text, after 20 short
        /// messages, through the core parser.
        case streamMath = "stream-math"

        /// Streams a paragraph with 50 formulas in its text and an alignment as long as a formula
        /// can be, after 20 short messages, through the core parser.
        case streamMathLimits = "stream-math-limits"

        /// Streams the last part of a table of 1,000 rows after 20 short messages.
        /// `-table-columns` sets the number of its columns.
        case streamLongTable = "stream-long-table"

        /// Scrolls down and back up through a conversation of 200 finished messages, laid out
        /// in the background before scrolling starts, the way an app lays out a conversation as
        /// it loads.
        case scrollTranscript = "scroll-transcript"

        /// Scrolls through the same conversation right after creating the documents of its
        /// messages, so they lay out off the main thread while the run measures. A row that the
        /// collection view prefetches lays out its first screen on the main actor.
        case scrollTranscriptCold = "scroll-transcript-cold"

        /// Opens the conversation of ``BenchmarkDocuments/scrollUpTranscript()`` at its end right
        /// after creating the documents of its messages, and scrolls up toward its top at the
        /// speed of `scroll-long`.
        ///
        /// Unless `-keep-place 0` turns it off, the rows keep the text at the top of the screen in
        /// place, as a chat does while the reader scrolls back. A row that lays out more of its text above that place scrolls the
        /// conversation by the distance that the text moved. When a row's height changes, the run
        /// keeps the row at the top of the screen where it was. The run counts the frames in which
        /// the text at the top of the screen moved by more than the scroll did.
        case scrollUpTranscript = "scroll-up-transcript"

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

        /// Scrolls down and back up through a finished 318 KB document.
        case scrollLong = "scroll-long"

        /// Scrolls down and back up through the finished `math` document of `fixtures/documents`,
        /// which holds formulas in every paragraph.
        case scrollMath = "scroll-math"

        /// Scrolls down and back up through eight finished documents like that of `stream-math`,
        /// each with other letters in its formulas.
        case scrollMathChat = "scroll-math-chat"

        /// Scrolls down and back up through the finished table of `stream-long-table`.
        case scrollLongTable = "scroll-long-table"

        /// Scrolls through the document of `scroll-long` as that run does, and switches its text
        /// between two sizes every ``Scenario/restyleInterval``, so the document lays out again
        /// while it scrolls.
        case restyleLong = "restyle-long"

        /// Shows the document of `scroll-long` a third of the way down, at rest, and switches its
        /// width between the full width and ``Scenario/resizeNarrowing`` points less every
        /// ``Scenario/restyleInterval``, as a rotation does. The row keeps the text at the top of
        /// the screen in place.
        case resizeLong = "resize-long"

        /// Scrolls down from the top of a finished document that is one paragraph of about 325,000
        /// UTF-16 code units, at the speed of `scroll-long`. At the width of an iPhone, the
        /// paragraph is taller than a run of the default length scrolls.
        case scrollParagraph = "scroll-paragraph"

        /// Shows the conversation of `scroll-transcript` a third of the way down, at rest, and
        /// switches between light and dark mode every ``Scenario/restyleInterval``.
        ///
        /// The run sets the appearance of the collection view, not of the view controller. A view
        /// controller that changes its appearance also updates the status bar, which belongs to
        /// the app and not to the library.
        case darkModeTranscript = "dark-mode-transcript"

        /// Runs four phases on the document of
        /// ``BenchmarkDocuments/markers(longSection:sections:)``, each for a quarter of the run,
        /// and shows a square in the top right corner in the color of the phase, so that a screen
        /// recording can tell the phases apart.
        ///
        /// The first phase scrolls at the speed of `scroll-long`, down and then up in each
        /// ``Scenario/markerScrollPeriod``, and switches the text between two sizes every
        /// ``Scenario/restyleInterval``. The second makes a paragraph on screen longer and shorter
        /// again every ``Scenario/editInterval``, at rest for half the phase and then while it
        /// scrolls down at ``Scenario/slowScrollSpeed``. The third shows the end of the document
        /// and removes its last section and adds it again every ``Scenario/editInterval``. The
        /// fourth shows the top of the document and switches between light and dark mode as
        /// `dark-mode-transcript` does.
        case relayoutMarkers = "relayout-markers"

        /// Opens the finished document of `stream-long` below a short question in a SwiftUI scroll
        /// view that keeps showing its end, and measures the three seconds after it opens.
        case openLongSwiftUI = "open-long-swiftui"

        /// Opens a finished document of about 349 KB of release notes, with a table in each section
        /// and links that the core finds in plain text, the way `open-long-swiftui` opens its
        /// document.
        case openTablesSwiftUI = "open-tables-swiftui"

        /// Opens the finished table of `stream-long-table` the way `open-long-swiftui` opens its
        /// document.
        case openLongTableSwiftUI = "open-long-table-swiftui"

        /// Streams each document in `fixtures/documents` through the core parser's C ABI in the
        /// appends of `make benchmark-core`, with math off and then on, and checks the parser
        /// budgets of `docs/Engineering.md`. It shows nothing.
        case coreAppends = "core-appends"

        /// Lays out the formulas of the math crate's corpus and of the layout's golden list in
        /// the core, cold and after a warm-up pass, and lays out and streams an open formula of
        /// 8,192 code units, against the budgets of `docs/Math.md`. It shows nothing.
        case coreFormulas = "core-formulas"

        /// Lays out each document in `fixtures/documents`, the first 800 points on the main actor
        /// and the whole document off it, five times each. It shows nothing.
        case coreLayout = "core-layout"

        /// Writes where everything lies in the documents of `fixtures/short-documents` and
        /// `fixtures/documents` to the folder that `-output` names, as ``DocumentGeometry``
        /// describes. It shows and measures nothing.
        case documentGeometry = "document-geometry"

        /// Drags the code of the card with the most of it on screen sideways, again and again in
        /// alternating directions, in a conversation whose replies hold two code cards each.
        ///
        /// Each drag touches the card ``Scenario/cardTouchLead`` before it moves, as a finger
        /// lands before a pan begins. It moves at ``Scenario/cardDragSpeed`` for
        /// ``Scenario/cardDragTime``, slows down at a scroll view's normal deceleration rate until
        /// it is slower than 20 points per second, and lifts. The next drag starts
        /// ``Scenario/cardRestTime`` later. Whenever the code rests at its start, the next drag
        /// first pulls it right past its start for ``Scenario/cardDragTime``, as far as the
        /// rubber band of a scroll view lets a finger at ``Scenario/cardDragSpeed`` pull it, and
        /// lets it spring back with ``Scenario/cardBounceTime``. `-card-lines` sets the number of
        /// lines in each card.
        case cardSideways = "card-sideways"

        /// Scrolls down and back up through the conversation of `card-sideways` at 2,400 points
        /// per second.
        case scrollCards = "scroll-cards"

        /// Scrolls down and back up at 2,400 points per second through a conversation whose replies
        /// each hold ten photos that the app draws, and first makes the views of ten photos to time
        /// them.
        case scrollImages = "scroll-images"

        /// Whether the run shows its messages in a SwiftUI scroll view, through the core parser.
        var showsSwiftUI: Bool {
            self == .streamLongSwiftUI || opensDocument
        }

        /// Whether the run measures the core alone, without views.
        var measuresCore: Bool {
            self == .coreAppends || self == .coreFormulas || self == .coreLayout
        }

        /// Whether the core parser reads the run's document from text with formulas.
        var readsMath: Bool {
            self == .streamMath || self == .streamMathLimits || self == .scrollMath
                || self == .scrollMathChat
        }

        /// Whether the run opens one finished document instead of streaming or scrolling.
        var opensDocument: Bool {
            self == .openLongSwiftUI || self == .openTablesSwiftUI || self == .openLongTableSwiftUI
        }

        /// Whether the run shows the table of 1,000 rows.
        var showsLongTable: Bool {
            self == .streamLongTable || self == .scrollLongTable || self == .openLongTableSwiftUI
        }

        /// Whether the run starts right after creating its documents, so they lay out off the
        /// main thread while it measures.
        var performsLayoutWhileMeasuring: Bool {
            self == .scrollTranscriptCold || self == .scrollUpTranscript
        }
    }

    var kind: Kind

    /// The longest time in seconds that the run streams or scrolls.
    ///
    /// A run that opens a document or measures the core ignores it.
    var seconds: Double

    /// Whether the streamed document colors its code with a ``BenchmarkHighlighter``.
    var highlightsCode = false

    /// Whether the content that a message gains while it streams fades in.
    var fadesNewContent = false

    /// The number of lines in the code block of `stream-code`.
    var codeLines = 400

    /// The number of lines in each code card of `card-sideways` and `scroll-cards`.
    var cardLines = 12

    /// The number of columns in the table of 1,000 rows, the last of which holds sentences.
    var tableColumns = 4

    /// How the run draws the code blocks of its documents, or `nil` for the built-in block.
    var renderer: RendererKind?

    /// Whether the run selects all the text of its last message once the message shows, the way a
    /// reader holds a selection while a document streams.
    var selectsLastMessage = false

    /// Whether the document of a run that reads math typesets its formulas. `-math 0` turns it off,
    /// so that the run shows what the same text costs as plain text.
    var typesetsMath = true

    /// Whether the rows of `scroll-up-transcript` keep the text at the top of the screen in
    /// place. `-keep-place 0` turns it off, so that the run shows how far that text moves in a
    /// host that only resizes its rows.
    var keepsReadingPlace = true

    /// What the rows of the collection view show.
    var rows = RowKind.surface

    /// Returns the path of the folder that `document-geometry` writes its files to, which `-output`
    /// names, or `nil` without one.
    static func outputFolder(_ arguments: [String]) -> String? {
        value(of: "-output", in: arguments)
    }

    /// Returns the argument after a launch argument, or `nil` if the launch lacks either.
    private static func value(of name: String, in arguments: [String]) -> String? {
        guard let index = arguments.firstIndex(of: name), index + 1 < arguments.endIndex else {
            return nil
        }
        return arguments[index + 1]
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

    /// The time between two changes of the text size in `restyle-long` or of the width in
    /// `resize-long`, and between two switches of `dark-mode-transcript`.
    static let restyleInterval: TimeInterval = 1

    /// The points by which `resize-long` narrows its document at every other change.
    static let resizeNarrowing: CGFloat = 40

    /// The time from the touch that starts a drag of `card-sideways` until the code moves.
    static let cardTouchLead: TimeInterval = 0.1

    /// The speed in points per second at which a drag of `card-sideways` moves the code.
    static let cardDragSpeed: CGFloat = 1_200

    /// How long a drag of `card-sideways` moves the code before it slows down.
    static let cardDragTime: TimeInterval = 0.25

    /// The time between the end of one drag of `card-sideways` and the touch of the next.
    static let cardRestTime: TimeInterval = 0.4

    /// The time constant of the critically damped spring that brings the code of `card-sideways`
    /// back to its start after a pull past it, which settles in about 0.6 seconds.
    static let cardBounceTime: TimeInterval = 0.08

    /// The time between two changes of the document's text in `relayout-markers`.
    static let editInterval: TimeInterval = 0.5

    /// The speed in points per second at which `relayout-markers` scrolls while it changes a
    /// paragraph on screen.
    static let slowScrollSpeed: CGFloat = 300

    /// The length of one turn of the text size phase of `relayout-markers`, which scrolls down
    /// and then up.
    static let markerScrollPeriod: TimeInterval = 3

    /// The time at the end of each ``markerScrollPeriod`` that the text size phase of
    /// `relayout-markers` scrolls up.
    ///
    /// With switches every ``restyleInterval``, about a third of them come while the document
    /// scrolls up.
    static let markerScrollUpTime: TimeInterval = 1.25

    /// Reads the runs from launch arguments such as `-scenario stream-code -seconds 20`.
    ///
    /// Without `-scenario`, every kind runs once. `-scenario` takes a comma-separated list.
    /// `-highlight 1` colors the code of the streamed document, `-code-lines 2000` sets the length
    /// of the code block of `stream-code`, `-card-lines 60` sets the length of the code cards of
    /// `card-sideways` and `scroll-cards`, and `-renderer streaming` draws code blocks with a
    /// renderer of the kind that ``RendererKind`` names. `-select 1` selects all the text of the
    /// last message once it shows, `-math 0` turns math off in the documents of `stream-math`,
    /// `stream-math-limits`, `scroll-math` and `scroll-math-chat`, and `-keep-place 0` lets the
    /// rows of `scroll-up-transcript` move the text at the top of the screen. The SwiftUI
    /// transcript always draws the built-in block and holds no selection, so its runs have neither.
    ///
    /// `-fade 1` fades in the content that a streamed message gains, except in the SwiftUI transcript
    /// and in rows of another kind than `surface` and `scroll-view`.
    ///
    /// `-table-columns 8` sets the number of columns of the table of 1,000 rows, and `-rows view`
    /// shows the messages in the rows that ``RowKind`` names.
    static func parse(_ arguments: [String]) -> [Scenario] {
        var seconds = 30.0
        var highlightsCode = false
        var fadesNewContent = false
        var codeLines = 400
        var cardLines = 12
        var tableColumns = 4
        var renderer: RendererKind?
        var selectsLastMessage = false
        var typesetsMath = true
        var keepsReadingPlace = true
        var rows = RowKind.surface
        var kinds = Kind.allCases
        var index = arguments.startIndex
        while index + 1 < arguments.endIndex {
            switch arguments[index] {
            case "-seconds":
                seconds = Double(arguments[index + 1]).flatMap { $0 > 0 ? $0 : nil } ?? seconds
            case "-highlight":
                highlightsCode = arguments[index + 1] == "1"
            case "-fade":
                fadesNewContent = arguments[index + 1] == "1"
            case "-code-lines":
                codeLines = Int(arguments[index + 1]) ?? codeLines
            case "-card-lines":
                cardLines = Int(arguments[index + 1]).flatMap { $0 > 0 ? $0 : nil } ?? cardLines
            case "-table-columns":
                tableColumns =
                    Int(arguments[index + 1]).flatMap { $0 > 0 ? $0 : nil } ?? tableColumns
            case "-renderer":
                renderer = RendererKind(rawValue: arguments[index + 1])
            case "-select":
                selectsLastMessage = arguments[index + 1] == "1"
            case "-math":
                typesetsMath = arguments[index + 1] != "0"
            case "-keep-place":
                keepsReadingPlace = arguments[index + 1] != "0"
            case "-rows":
                rows = RowKind(rawValue: arguments[index + 1]) ?? rows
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
                fadesNewContent: !$0.showsSwiftUI && [.surface, .scrollView].contains(rows)
                    && fadesNewContent,
                codeLines: codeLines,
                cardLines: cardLines,
                tableColumns: tableColumns,
                renderer: $0.showsSwiftUI ? nil : renderer,
                selectsLastMessage: !$0.showsSwiftUI && selectsLastMessage,
                typesetsMath: typesetsMath,
                keepsReadingPlace: keepsReadingPlace,
                rows: rows
            )
        }
    }
}
