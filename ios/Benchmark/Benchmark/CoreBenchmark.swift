import CRorkMarkdown
import CoreText
import Foundation
import RorkMarkdown
import UIKit

/// Measures the core without drawing, for `core-appends`, `core-formulas` and `core-layout`.
///
/// Each measurement prints one line that starts with `BENCHMARK` and holds JSON, and each run ends
/// with a line that lists the budgets it went over and the device's thermal state and Low Power
/// Mode when the run started and ended. The runs stay on the main actor, where the
/// library appends and lays out an open paragraph, except the layout of whole replies, which runs
/// where a reply's layout job runs. They pause between measurements so that the main run loop
/// keeps turning.
@MainActor
enum CoreBenchmark {
    /// Runs the measurements of `kind`, which is `core-appends`, `core-formulas` or `core-layout`.
    static func run(_ kind: Scenario.Kind) async {
        let start = BenchmarkViewController.DeviceConditions.Reading()
        let output = Output(
            scenario: kind.rawValue,
            device: BenchmarkViewController.deviceName,
            system: UIDevice.current.systemVersion
        )
        let over: [String]
        switch kind {
        case .coreAppends:
            over = await measureAppends(output)
        case .coreFormulas:
            do {
                over = try await measureFormulas(output)
            } catch {
                over = ["The core refused a formula: \(error)."]
            }
        case .coreLayout:
            over = await measureLayout(output)
        default:
            return
        }
        output.print(
            Budgets(
                overBudget: over,
                conditions: .init(start: start, end: .init())
            )
        )
    }

    /// The documents in `fixtures/documents`, in the order that `make benchmark-core` reports
    /// them.
    private static let documents = [
        "mixed", "steps", "math", "code-400", "code-2000", "table-1000", "paragraph",
    ]

    /// How many times each document streams and parses, as in `make benchmark-core`.
    private static let runs = 5

    /// How much longer than TextKit 2 the core may take to lay out a whole reply at the median,
    /// as a fraction of TextKit 2's median.
    ///
    /// Where the core lays out at most one unit of a document, both engines do nearly the same
    /// work. On an iPhone 17 Pro (2026-12-21), their medians in those documents differed by up
    /// to 2.8% in four launches. The margin keeps that noise out of the layout budget.
    private static let layoutMargin = 0.05

    /// An append budget of `docs/Engineering.md`, in microseconds.
    private struct AppendBudget {
        var documents: [String]
        var p50: Double
        var p99: Double
        var oneShot: Double?
    }

    private static let appendBudgets = [
        AppendBudget(documents: ["mixed", "steps", "math"], p50: 50, p99: 250, oneShot: 10_000),
        AppendBudget(documents: ["code-400"], p50: 20, p99: 100, oneShot: nil),
    ]

    /// What one stream of a document measured, in nanoseconds.
    private struct StreamTimes {
        var appends: Int
        var p50: UInt64
        var p99: UInt64
        var max: UInt64
        var finish: UInt64
        var snapshot: UInt64
    }

    private struct AppendReport: Encodable {
        var document: String
        var math: Bool
        var bytes: Int
        var appends: Int
        var appendP50Microseconds: Double
        var appendP99Microseconds: Double
        var appendMaxMicroseconds: Double
        var finishMicroseconds: Double
        var snapshotMicroseconds: Double
        var oneShotMilliseconds: Double
    }

    private static func measureAppends(_ output: Output) async -> [String] {
        var over: [String] = []
        let texts = documents.map { name in
            (name, resource(name, extension: "md", subdirectory: "documents"))
        }
        _ = stream(ReplyAppends.split(texts[0].1), math: true)
        for math in [false, true] {
            for (name, text) in texts {
                let appends = ReplyAppends.split(text)
                var streams: [StreamTimes] = []
                var oneShots: [UInt64] = []
                for _ in 0..<runs {
                    streams.append(stream(appends, math: math))
                    oneShots.append(parse(text, math: math))
                    await pause()
                }
                let report = AppendReport(
                    document: name,
                    math: math,
                    bytes: text.count,
                    appends: streams[0].appends,
                    appendP50Microseconds: median(streams.map(\.p50)) / 1e3,
                    appendP99Microseconds: median(streams.map(\.p99)) / 1e3,
                    appendMaxMicroseconds: median(streams.map(\.max)) / 1e3,
                    finishMicroseconds: median(streams.map(\.finish)) / 1e3,
                    snapshotMicroseconds: median(streams.map(\.snapshot)) / 1e3,
                    oneShotMilliseconds: median(oneShots) / 1e6
                )
                output.print(report)
                over += check(report)
            }
        }
        return over
    }

    private static func check(_ report: AppendReport) -> [String] {
        guard let budget = appendBudgets.first(where: { $0.documents.contains(report.document) })
        else {
            return []
        }
        let label = "\(report.document) with math \(report.math ? "on" : "off")"
        var over: [String] = []
        if report.appendP50Microseconds > budget.p50 {
            over.append("\(label): append median \(report.appendP50Microseconds) µs")
        }
        if report.appendP99Microseconds > budget.p99 {
            over.append("\(label): append 99th percentile \(report.appendP99Microseconds) µs")
        }
        if let oneShot = budget.oneShot, report.oneShotMilliseconds * 1e3 > oneShot {
            over.append("\(label): one-shot parse \(report.oneShotMilliseconds) ms")
        }
        return over
    }

    private static func makeParser(math: Bool) -> OpaquePointer? {
        var parser: OpaquePointer?
        let status = rmd_parser_create(math ? RMD_PARSER_MATH_ALL : 0, &parser)
        precondition(status == RMD_OK, "The core could not create a parser: \(status).")
        return parser
    }

    private static func stream(_ appends: [[UInt8]], math: Bool) -> StreamTimes {
        var parser = makeParser(math: math)
        defer {
            _ = rmd_parser_free(&parser)
        }
        var times: [UInt64] = []
        times.reserveCapacity(appends.count)
        for bytes in appends {
            times.append(append(bytes, to: parser))
        }
        let finish = call(parser) { rmd_parser_finish($0, &$1) }
        let snapshot = call(parser) { rmd_parser_snapshot($0, &$1) }
        times.sort()
        return StreamTimes(
            appends: times.count,
            p50: percentile(times, 50),
            p99: percentile(times, 99),
            max: times.last ?? 0,
            finish: finish,
            snapshot: snapshot
        )
    }

    private static func parse(_ text: [UInt8], math: Bool) -> UInt64 {
        var parser = makeParser(math: math)
        defer {
            _ = rmd_parser_free(&parser)
        }
        return append(text, to: parser) + call(parser) { rmd_parser_finish($0, &$1) }
    }

    /// Appends `bytes` and returns how long the call took, leaving out freeing its patch.
    private static func append(_ bytes: [UInt8], to parser: OpaquePointer?) -> UInt64 {
        bytes.withUnsafeBufferPointer { bytes in
            call(parser) { rmd_parser_append($0, bytes.baseAddress, bytes.count, &$1) }
        }
    }

    /// Makes one call that returns a patch and returns how long the call took, leaving out
    /// freeing the patch.
    private static func call(
        _ parser: OpaquePointer?,
        _ export: (OpaquePointer?, inout OpaquePointer?) -> RmdStatus
    ) -> UInt64 {
        var buffer: OpaquePointer?
        let start = now()
        let status = export(parser, &buffer)
        let elapsed = now() - start
        _ = rmd_buffer_free(&buffer)
        precondition(
            [RMD_OK, RMD_NO_CHANGE, RMD_SNAPSHOT_SERVED].contains(status),
            "The core refused a call: \(status)."
        )
        return elapsed
    }

    /// The length in UTF-16 code units of the open formula, the longest that typesets.
    private static let openLength = 8_192

    /// The fresh font states that the cold measurement creates after the first.
    private static let coldStates = 20

    /// The layouts of the open formula that the measurement times.
    private static let openLayouts = 20

    /// The lengths at the 99th percentile of the measured inline and display formulas, from
    /// `docs/Math.md`, with the bar of the 99th percentile that their median time keeps, and the
    /// length of the longest measured display formula, which only reports its time.
    private static let tails: [(isDisplay: Bool, length: Int, bar: Double?)] = [
        (false, 152, 150), (true, 314, 1_000), (true, 1_520, nil),
    ]

    /// The formulas that each tail length builds.
    private static let tailVariants = 20

    private struct ColdReport: Encodable {
        var measurement = "cold"

        /// The first formula of the process, with the math font created and added to a state
        /// that already laid out text.
        var firstMicroseconds: Double

        /// The part of the first formula that created and added the math font.
        var firstFontsMicroseconds: Double

        /// The part of that which Core Text took to create the math font.
        var firstFontCreationMicroseconds: Double

        /// The median over the fresh states after the first, measured the same way.
        var medianMicroseconds: Double

        /// The median over the same states of the layout alone, after the math font was added.
        var layoutMedianMicroseconds: Double
    }

    private struct ParagraphReport: Encodable {
        var measurement = "paragraph"

        /// The median time to lay out a paragraph of one letter without a formula, the part of
        /// each formula's time that any paragraph takes.
        var medianMicroseconds: Double
    }

    private struct FormulaReport: Encodable {
        var measurement: String
        var formulas: Int
        var shownAsSource: Int
        var lengthMedian: Int
        var lengthMax: Int
        var medianMicroseconds: Double
        var p99Microseconds: Double
        var maxMicroseconds: Double
    }

    private struct OpenReport: Encodable {
        var measurement = "open"
        var length: Int
        var shownAsSource: Bool
        var appendMedianMicroseconds: Double
        var appendMaxMicroseconds: Double
        var layoutMedianMicroseconds: Double
        var layoutMaxMicroseconds: Double
    }

    private static func measureFormulas(
        _ output: Output
    ) async throws(CoreFontState.Failure) -> [String] {
        let samples = FormulaSample.corpus()
        var over: [String] = []
        let cold = try measureCold(samples[0])
        output.print(cold)
        if cold.firstMicroseconds > 2_000 {
            over.append("cold: first formula \(cold.firstMicroseconds) µs")
        }
        await pause()

        let fonts = try FormulaFonts()
        var typeset: [FormulaSample] = []
        var shown: [FormulaSample] = []
        for (index, sample) in samples.enumerated() {
            let list = try fonts.displayList(for: sample, identity: index, isClosed: false)
            if try list.formulasShownAsSource().isEmpty {
                typeset.append(sample)
            } else {
                shown.append(sample)
            }
        }
        output.print(try measureParagraph(with: fonts))
        await pause()

        for isDisplay in [false, true] {
            let report = try measure(
                typeset.filter { $0.isDisplay == isDisplay },
                with: fonts,
                name: isDisplay ? "display" : "inline",
                shownAsSource: shown.count(where: { $0.isDisplay == isDisplay })
            )
            output.print(report)
            let (p50, p99): (Double, Double) = isDisplay ? (150, 1_000) : (30, 150)
            if report.medianMicroseconds > p50 {
                over.append("\(report.measurement): median \(report.medianMicroseconds) µs")
            }
            if report.p99Microseconds > p99 {
                over.append("\(report.measurement): 99th percentile \(report.p99Microseconds) µs")
            }
            await pause()
        }

        for (isDisplay, length, bar) in tails {
            let pieces = typeset.filter { $0.isDisplay == isDisplay }.map(\.content).filter {
                !$0.contains("\\tag")
            }
            let report = try measure(
                (0..<tailVariants).map { variant in
                    FormulaSample(
                        joining: pieces,
                        from: variant,
                        length: length,
                        isDisplay: isDisplay
                    )
                },
                with: fonts,
                name: "\(isDisplay ? "display" : "inline") of \(length) code units",
                shownAsSource: 0
            )
            output.print(report)
            if let bar, report.medianMicroseconds > bar {
                over.append("\(report.measurement): median \(report.medianMicroseconds) µs")
            }
            await pause()
        }

        let open = try measureOpen(typeset.map(\.content), with: fonts)
        output.print(open)
        if open.shownAsSource {
            over.append("open: the formula of \(open.length) code units showed as its source")
        }
        let total = open.appendMedianMicroseconds + open.layoutMedianMicroseconds
        if total > 4_000 {
            over.append("open: append and layout \(total) µs at the median")
        }
        let slowest = open.appendMaxMicroseconds + open.layoutMaxMicroseconds
        if slowest > 4_000 {
            over.append("open: slowest append and layout \(slowest) µs")
        }
        return over
    }

    /// Times the first formula in fresh states that laid out text, the first of them the first
    /// formula of the process.
    private static func measureCold(
        _ sample: FormulaSample
    ) throws(CoreFontState.Failure) -> ColdReport {
        var totals: [UInt64] = []
        var layouts: [UInt64] = []
        var creations: [UInt64] = []
        for _ in 0...coldStates {
            let (state, textFonts) = try FormulaFonts.textState()
            let start = now()
            let fonts = try FormulaFonts(state: state, textFonts: textFonts)
            let layoutStart = now()
            _ = try fonts.displayList(for: sample, identity: 0)
            let end = now()
            totals.append(end - start)
            layouts.append(end - layoutStart)
            creations.append(fonts.mathFontCreation)
        }
        return ColdReport(
            firstMicroseconds: Double(totals[0]) / 1e3,
            firstFontsMicroseconds: Double(totals[0] - layouts[0]) / 1e3,
            firstFontCreationMicroseconds: Double(creations[0]) / 1e3,
            medianMicroseconds: median(Array(totals.dropFirst())) / 1e3,
            layoutMedianMicroseconds: median(Array(layouts.dropFirst())) / 1e3
        )
    }

    /// Times the layout of a paragraph of one letter in `fonts`, without a formula.
    private static func measureParagraph(
        with fonts: FormulaFonts
    ) throws(CoreFontState.Failure) -> ParagraphReport {
        var times: [UInt64] = []
        for _ in 0..<200 {
            let start = now()
            _ = try fonts.state.displayList(
                for: "x",
                runs: [
                    CoreFontState.StyleRun(range: 0..<1, fontInstance: fonts.text, textStyle: 0)
                ],
                style: CoreFontState.ParagraphStyle(width: FormulaFonts.width)
            )
            times.append(now() - start)
        }
        return ParagraphReport(medianMicroseconds: median(times) / 1e3)
    }

    /// Lays out each sample once in `fonts` and reports the times of those that typeset.
    private static func measure(
        _ samples: [FormulaSample],
        with fonts: FormulaFonts,
        name: String,
        shownAsSource: Int
    ) throws(CoreFontState.Failure) -> FormulaReport {
        var times: [UInt64] = []
        var lengths: [Int] = []
        var shownAsSource = shownAsSource
        for (index, sample) in samples.enumerated() {
            let start = now()
            let list = try fonts.displayList(for: sample, identity: index)
            let elapsed = now() - start
            if try list.formulasShownAsSource().isEmpty {
                times.append(elapsed)
                lengths.append(sample.length)
            } else {
                shownAsSource += 1
            }
        }
        times.sort()
        lengths.sort()
        return FormulaReport(
            measurement: name,
            formulas: times.count,
            shownAsSource: shownAsSource,
            lengthMedian: lengths.isEmpty ? 0 : lengths[lengths.count / 2],
            lengthMax: lengths.last ?? 0,
            medianMicroseconds: Double(percentile(times, 50)) / 1e3,
            p99Microseconds: Double(percentile(times, 99)) / 1e3,
            maxMicroseconds: Double(times.last ?? 0) / 1e3
        )
    }

    /// Times the appends that end in the last 512 bytes of a reply whose display formula of
    /// ``openLength`` code units is still open, and the layout of that formula while it is open.
    private static func measureOpen(
        _ pieces: [String],
        with fonts: FormulaFonts
    ) throws(CoreFontState.Failure) -> OpenReport {
        let rows = pieces.filter { !$0.contains("$") && !$0.contains("\\tag") }
        var content = ""
        var index = 0
        while content.utf16.count < openLength {
            content += rows[index % rows.count] + " \\\\\n"
            index += 1
        }
        while content.utf16.count > openLength {
            content.removeLast()
        }
        let reply = Array(("$$\n" + content).utf8)
        let appends = ReplyAppends.split(reply)
        var appendTimes: [UInt64] = []
        for _ in 0..<runs {
            var parser = makeParser(math: true)
            var end = 0
            for bytes in appends {
                let time = append(bytes, to: parser)
                end += bytes.count
                if end > reply.count - 512 {
                    appendTimes.append(time)
                }
            }
            _ = rmd_parser_free(&parser)
        }
        let sample = FormulaSample(content: content, isDisplay: true)
        var shown = false
        var layoutTimes: [UInt64] = []
        for _ in 0..<openLayouts {
            let start = now()
            let list = try fonts.displayList(for: sample, identity: 0, isClosed: false)
            layoutTimes.append(now() - start)
            if try !list.formulasShownAsSource().isEmpty {
                shown = true
            }
        }
        return OpenReport(
            length: content.utf16.count,
            shownAsSource: shown,
            appendMedianMicroseconds: median(appendTimes) / 1e3,
            appendMaxMicroseconds: Double(appendTimes.max() ?? 0) / 1e3,
            layoutMedianMicroseconds: median(layoutTimes) / 1e3,
            layoutMaxMicroseconds: Double(layoutTimes.max() ?? 0) / 1e3
        )
    }

    /// The width in points that `core-layout` lays out at, that of a message on an iPhone 17 Pro.
    private static let layoutWidth: CGFloat = 370

    /// The height in points of the first screen that `core-layout` times, about that of an
    /// iPhone 17 Pro's screen.
    private static let firstScreenHeight: CGFloat = 800

    /// What one layout of a document measured, in nanoseconds, and how many units it has.
    private struct LayoutTimes {
        var firstScreen: UInt64
        var whole: UInt64
        var units: Int
        var coreUnits: Int
    }

    private struct LayoutReport: Encodable {
        var document: String
        var engine: String
        var bytes: Int
        var units: Int
        var coreUnits: Int
        var firstScreenMilliseconds: Double
        var wholeMilliseconds: Double
    }

    /// Lays out each document with TextKit 2 and with the core, and prints the medians.
    ///
    /// In the job for the whole reply, both engines prepare the glyph runs that strips draw, as
    /// every reply that the core lays out does. The first screen lays out without them in both
    /// engines. The two times thus differ only in the engine that lays out the text.
    ///
    /// - Returns: The documents with units that the core laid out whose whole layout took the
    ///   core longer at the median than TextKit 2 by more than ``layoutMargin``, which the
    ///   layout budget of `docs/TextEngineMeasurements.md` rules out.
    private static func measureLayout(_ output: Output) async -> [String] {
        let drewTextWithMetal = MarkdownSurfaceView.drawsTextWithMetalByDefault
        MarkdownSurfaceView.drawsTextWithMetalByDefault = true
        defer {
            MarkdownSurfaceView.drawsTextWithMetalByDefault = drewTextWithMetal
        }
        let style = LayoutStyle.standard(
            for: UITraitCollection(preferredContentSizeCategory: .large)
        )
        let texts = documents.map { name in
            (
                name,
                String(
                    decoding: resource(name, extension: "md", subdirectory: "documents"),
                    as: UTF8.self
                )
            )
        }
        let engines = [false, true]
        for laysOutTextWithCore in engines {
            _ = await layOut(texts[0].1, style: style, laysOutTextWithCore: laysOutTextWithCore)
        }
        var over: [String] = []
        for (name, text) in texts {
            var times: [[LayoutTimes]] = engines.map { _ in [] }
            for _ in 0..<runs {
                for (index, laysOutTextWithCore) in engines.enumerated() {
                    times[index].append(
                        await layOut(text, style: style, laysOutTextWithCore: laysOutTextWithCore)
                    )
                    await pause()
                }
            }
            for (index, laysOutTextWithCore) in engines.enumerated() {
                output.print(
                    LayoutReport(
                        document: name,
                        engine: laysOutTextWithCore ? "core" : "textkit",
                        bytes: text.utf8.count,
                        units: times[index][0].units,
                        coreUnits: times[index][0].coreUnits,
                        firstScreenMilliseconds: median(times[index].map(\.firstScreen)) / 1e6,
                        wholeMilliseconds: median(times[index].map(\.whole)) / 1e6
                    )
                )
            }
            let textKit = median(times[0].map(\.whole)) / 1e6
            let core = median(times[1].map(\.whole)) / 1e6
            if times[1][0].coreUnits > 0, core > textKit * (1 + layoutMargin) {
                over.append(
                    "\(name): the core laid out the whole reply in \(core) ms at the median, "
                        + "and TextKit 2 in \(textKit) ms."
                )
            }
        }
        return over
    }

    /// Lays out the first screen of a parsed reply on the main actor, then the whole reply of
    /// another copy in the job that a view's reply runs off the main actor.
    ///
    /// Neither time includes the parse. Both copies parse on the main actor, so the first screen
    /// takes the path of a short reply's first draw and not the job that lays out the first screen
    /// of a long one. The whole reply's time ends when its last result is in place on the main
    /// actor.
    private static func layOut(
        _ text: String,
        style: LayoutStyle,
        laysOutTextWithCore: Bool
    ) async -> LayoutTimes {
        let screen = ReplyDocument(
            width: layoutWidth,
            style: style,
            laysOutTextWithCore: laysOutTextWithCore,
            schedule: { _ in },
            largeTextLength: .max
        )
        screen.update(text: text, isComplete: true)
        screen.layout.synchronousBudget = .zero
        var start = now()
        screen.layout.ensureLayout(in: 0..<firstScreenHeight)
        let firstScreen = now() - start
        let jobs = HeldJobs()
        let whole = ReplyDocument(
            width: layoutWidth,
            style: style,
            laysOutTextWithCore: laysOutTextWithCore,
            schedule: { jobs.schedule($0) },
            largeTextLength: .max
        )
        whole.update(text: text, isComplete: true)
        start = now()
        jobs.start()
        await whole.layout.laidOut()
        let wholeTime = now() - start
        let units = whole.layout.allUnits()
        return LayoutTimes(
            firstScreen: firstScreen,
            whole: wholeTime,
            units: units.count,
            coreUnits: units.count { $0.layout is CoreBlockLayout }
        )
    }

    /// Holds the layout jobs that a reply schedules until ``start()``, so that a time can start
    /// after the parse, and runs those it schedules later as a reply's default scheduler does.
    @MainActor
    private final class HeldJobs {
        private var held: [@MainActor @Sendable () -> Void] = []
        private var isStarted = false

        func schedule(_ job: @escaping @MainActor @Sendable () -> Void) {
            if isStarted {
                Task { job() }
            } else {
                held.append(job)
            }
        }

        func start() {
            isStarted = true
            let jobs = held
            held.removeAll()
            for job in jobs {
                job()
            }
        }
    }

    private struct Budgets: Encodable {
        /// The budgets that the run went over, empty when it kept every one.
        var overBudget: [String]

        var conditions: BenchmarkViewController.DeviceConditions
    }

    private static func now() -> UInt64 {
        clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
    }

    private static func pause() async {
        try? await Task.sleep(for: .milliseconds(20))
    }

    /// Returns the nearest-rank percentile of times sorted from the shortest.
    private static func percentile(_ sorted: [UInt64], _ percent: Int) -> UInt64 {
        let rank = max((sorted.count * percent + 99) / 100, 1)
        return sorted.isEmpty ? 0 : sorted[rank - 1]
    }

    private static func median(_ times: [UInt64]) -> Double {
        let sorted = times.sorted()
        return sorted.isEmpty ? 0 : Double(sorted[sorted.count / 2])
    }
}

/// Returns the bytes of a file that the app carries.
private func resource(_ name: String, extension: String, subdirectory: String? = nil) -> [UInt8] {
    guard
        let url = Bundle.main.url(
            forResource: name,
            withExtension: `extension`,
            subdirectory: subdirectory
        ),
        let data = try? Data(contentsOf: url)
    else {
        preconditionFailure("The app carries no \(name).\(`extension`).")
    }
    return Array(data)
}

/// Prints the measurements of one scenario, each after the scenario's name, the device and its
/// system.
private struct Output {
    var scenario: String
    var device: String
    var system: String

    func print(_ fields: some Encodable) {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        let line = Line(output: self, fields: fields)
        guard let data = try? encoder.encode(line) else {
            preconditionFailure("A measurement of \(scenario) cannot be encoded.")
        }
        Swift.print("BENCHMARK " + String(decoding: data, as: UTF8.self))
    }

    private struct Line<Fields: Encodable>: Encodable {
        var output: Output
        var fields: Fields

        private enum CodingKeys: String, CodingKey {
            case scenario
            case device
            case system
        }

        func encode(to encoder: any Encoder) throws {
            try fields.encode(to: encoder)
            var container = encoder.container(keyedBy: CodingKeys.self)
            try container.encode(output.scenario, forKey: .scenario)
            try container.encode(output.device, forKey: .device)
            try container.encode(output.system, forKey: .system)
        }
    }
}

/// A formula of the corpora, as the paragraph text that the core reads it from.
private struct FormulaSample {
    var content: String
    var isDisplay: Bool

    init(content: String, isDisplay: Bool) {
        self.content = content
        self.isDisplay = isDisplay
    }

    /// Joins the pieces from `start` on, twice around, as the rows of a display formula or as a
    /// list in an inline one, and leaves out each piece that would make the formula longer than
    /// `length` code units.
    init(joining pieces: [String], from start: Int, length: Int, isDisplay: Bool) {
        let separator = isDisplay ? " \\\\ " : ", "
        var content = ""
        for offset in 0..<2 * pieces.count {
            let piece = pieces[(start + offset) % pieces.count]
            let joined = content.isEmpty ? piece : content + separator + piece
            if joined.utf16.count <= length {
                content = joined
            }
        }
        self.init(content: content, isDisplay: isDisplay)
    }

    /// The length of the formula's TeX in UTF-16 code units.
    var length: Int {
        content.utf16.count
    }

    /// The text of the paragraph that holds only the formula, which for an inline formula still
    /// open lacks the closing U+2069 as the parser's text does.
    func text(isClosed: Bool) -> String {
        isDisplay ? content : "\u{2066}" + content + (isClosed ? "\u{2069}" : "")
    }

    /// Reads the distinct formulas of the math crate's corpus and the layout's golden list, each
    /// a line in `$…$` or `$$…$$`.
    static func corpus() -> [FormulaSample] {
        var seen: Set<String> = []
        var samples: [FormulaSample] = []
        for file in ["corpus", "formulas"] {
            let text = String(decoding: resource(file, extension: "txt"), as: UTF8.self)
            for line in text.split(separator: "\n") {
                let isDisplay = line.count > 4 && line.hasPrefix("$$") && line.hasSuffix("$$")
                let delimiter = isDisplay ? 2 : 1
                if seen.insert(String(line)).inserted {
                    samples.append(
                        FormulaSample(
                            content: String(line.dropFirst(delimiter).dropLast(delimiter)),
                            isDisplay: isDisplay
                        )
                    )
                }
            }
        }
        return samples
    }
}

/// A font state with the system fonts of a reply's text and STIX Two Math at the size that
/// matches the x-height of the system font.
private struct FormulaFonts {
    /// The point size of the body text that the formulas sit in.
    static let textSize: CGFloat = 17

    /// The width of a paragraph, that of a message on an iPhone 17 Pro.
    static let width: CGFloat = 370

    let state: CoreFontState
    let formulas: CoreFontState.Formulas

    /// The time in nanoseconds that Core Text took to create the math font at both sizes.
    let mathFontCreation: UInt64

    /// The index of the system font of body text.
    var text: UInt16 {
        formulas.textFonts.regular
    }

    /// Creates a state that holds the system fonts of a reply's text, which also set the text of
    /// formulas, and has laid out a paragraph in each, as the state of a reply does once its
    /// text is on screen.
    static func textState() throws(CoreFontState.Failure) -> (
        state: CoreFontState, textFonts: CoreFontState.FormulaTextFonts
    ) {
        let state = try CoreFontState()
        let regular = UIFont.systemFont(ofSize: textSize)
        let boldItalic =
            regular.fontDescriptor.withSymbolicTraits([.traitBold, .traitItalic])
            .map { UIFont(descriptor: $0, size: textSize) } ?? regular
        let text = try state.add(regular)
        let textFonts = CoreFontState.FormulaTextFonts(
            regular: text,
            bold: try state.add(UIFont.boldSystemFont(ofSize: textSize)),
            italic: try state.add(UIFont.italicSystemFont(ofSize: textSize)),
            boldItalic: try state.add(boldItalic),
            sansSerif: text,
            monospace: try state.add(
                UIFont.monospacedSystemFont(ofSize: textSize, weight: .regular)
            )
        )
        let fonts = [
            textFonts.regular, textFonts.bold, textFonts.italic, textFonts.boldItalic,
            textFonts.monospace,
        ]
        _ = try state.displayList(
            for: String(repeating: "x", count: fonts.count),
            runs: fonts.enumerated().map { offset, font in
                CoreFontState.StyleRun(range: offset..<offset + 1, fontInstance: font, textStyle: 0)
            },
            style: CoreFontState.ParagraphStyle(width: width)
        )
        return (state, textFonts)
    }

    init() throws(CoreFontState.Failure) {
        let (state, textFonts) = try Self.textState()
        try self.init(state: state, textFonts: textFonts)
    }

    /// Creates the math font and adds it to a state from ``textState()``.
    init(
        state: CoreFontState,
        textFonts: CoreFontState.FormulaTextFonts
    ) throws(CoreFontState.Failure) {
        self.state = state
        let start = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
        let name = "STIXTwoMath-Regular" as CFString
        let unscaled = CTFontCreateWithName(name, Self.textSize, nil)
        let xHeight = UIFont.systemFont(ofSize: Self.textSize).xHeight
        let math = CTFontCreateWithName(
            name,
            Self.textSize * xHeight / CTFontGetXHeight(unscaled),
            nil
        )
        mathFontCreation = clock_gettime_nsec_np(CLOCK_UPTIME_RAW) - start
        formulas = CoreFontState.Formulas(
            formulas: [],
            mathFont: try state.add(math),
            textFonts: textFonts,
            textStyle: 1,
            errorTextStyle: 2,
            ruleColorRole: 0
        )
    }

    /// Lays out `sample` as a paragraph of its own.
    func displayList(
        for sample: FormulaSample,
        identity: Int,
        isClosed: Bool = true
    ) throws(CoreFontState.Failure) -> CoreDisplayList {
        let text = sample.text(isClosed: isClosed)
        var formulas = formulas
        formulas.formulas = [
            CoreFontState.Formula(
                range: 0..<text.utf8.count,
                identity: UInt32(identity),
                isClosed: isClosed,
                isDisplay: sample.isDisplay
            )
        ]
        return try state.displayList(
            for: text,
            runs: [
                CoreFontState.StyleRun(
                    range: 0..<text.utf8.count,
                    fontInstance: self.text,
                    textStyle: 0
                )
            ],
            style: CoreFontState.ParagraphStyle(width: Self.width),
            formulas: formulas
        )
    }
}
