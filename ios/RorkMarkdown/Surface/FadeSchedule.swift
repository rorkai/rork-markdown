import QuartzCore

/// When each word that a document gains while it streams starts to fade in.
///
/// The schedule names a word by its place in the source text. The source only grows while the
/// document streams, so a word keeps its time in every new layout, and also when later text turns
/// it into a link or a heading.
struct FadeSchedule {
    /// The time in seconds that a word takes to fade in.
    static let duration: CFTimeInterval = 0.25

    /// The longest time in seconds from an update to the start of its last word.
    static let longestDelay: CFTimeInterval = 0.25

    /// The longest time in seconds between the starts of two words.
    static let longestWordDelay: CFTimeInterval = 0.03

    /// The shortest time in seconds between the starts of two words, which is one frame of a fade.
    ///
    /// If an update adds more words than that leaves room for, some of them start together.
    static let shortestWordDelay: CFTimeInterval = 1.0 / 60

    /// The most UTF-16 code units in a paragraph or a line of code that text can fade into.
    ///
    /// The view finds the places of a text on the main actor in every update, which takes about
    /// 0.08 ms for each 1,000 code units in an optimized build (iOS 27.2 simulator, 2026-12-25).
    static let longestText = 16_384

    /// The text of some offsets in the source, which starts to fade in at one time.
    private struct Step {
        let source: Range<Int>
        let start: CFTimeInterval
    }

    /// The steps that still fade in, in the order of their starts.
    private var steps: [Step] = []

    /// The offset in the source up to which the view has shown the document.
    ///
    /// Only text after it fades in.
    private(set) var shownEnd: Int

    private var latestStart: CFTimeInterval = -.infinity
    private var latestUpdate: CFTimeInterval = -.infinity

    /// Creates a schedule for a view that already shows text, which does not fade in.
    ///
    /// - Parameter shownEnd: The offset in the source where that text ends.
    init(shownEnd: Int) {
        self.shownEnd = shownEnd
    }

    /// The time at which the last word has faded in, or `nil` when no word fades in.
    var end: CFTimeInterval? {
        steps.last.map { $0.start + Self.duration }
    }

    /// Schedules the words that an update adds.
    ///
    /// The words start one after another, and after the words of the updates before. They spread
    /// over the time that passed since the last update, which is about when the next one comes.
    /// Words that still wait for their start then never pile up while updates keep coming.
    ///
    /// - Parameters:
    ///   - words: The offsets in the source where the new words start, in order. All of them lie
    ///     at or after ``shownEnd``.
    ///   - end: The offset in the source where the last word ends.
    ///   - now: The time at which the view shows the update.
    mutating func add(_ words: [Int], through end: Int, at now: CFTimeInterval) {
        steps.removeAll { !Self.isRunning($0.start, at: now) }
        guard !words.isEmpty else {
            return
        }
        let first = max(now, latestStart)
        let last = now + min(Self.longestDelay, now - latestUpdate)
        let span = max(0, last - first)
        let groups = min(words.count, max(1, Int((span / Self.shortestWordDelay).rounded())))
        let delay = min(Self.longestWordDelay, span / Double(groups))
        let continues = latestStart > now
        for group in 0..<groups {
            let start = first + delay * Double(continues ? group + 1 : group)
            let word = words[group * words.count / groups]
            let next = group + 1 < groups ? words[(group + 1) * words.count / groups] : end
            steps.append(Step(source: word..<max(word, next), start: start))
            latestStart = start
        }
        latestUpdate = now
    }

    /// Notes that the view has shown the document up to an offset in the source.
    mutating func show(through end: Int) {
        shownEnd = max(shownEnd, end)
    }

    /// Returns whether content that starts to fade in at a time has not faded in yet.
    static func isRunning(_ start: CFTimeInterval, at now: CFTimeInterval) -> Bool {
        start + duration > now
    }

    /// Returns when the text at an offset in the source starts to fade in.
    ///
    /// - Parameters:
    ///   - offset: The offset in the source.
    ///   - now: The current time.
    /// - Returns: `nil` when the text shows already.
    func start(at offset: Int, now: CFTimeInterval) -> CFTimeInterval? {
        let step = steps.last { $0.source.contains(offset) }
        return step.flatMap { Self.isRunning($0.start, at: now) ? $0.start : nil }
    }

    /// Returns whether any text of some offsets in the source still fades in.
    func isFading(_ source: Range<Int>, now: CFTimeInterval) -> Bool {
        steps.contains { $0.source.overlaps(source) && Self.isRunning($0.start, at: now) }
    }

    /// Returns the parts of a fragment's text that still fade in.
    ///
    /// - Parameters:
    ///   - text: The fragment's text with its places in the source.
    ///   - now: The current time.
    /// - Returns: Ranges of UTF-16 offsets in the order of the text with their starts, which never
    ///   overlap.
    func fadingRanges(
        in text: SourceMappedText,
        now: CFTimeInterval
    ) -> [(range: Range<Int>, start: CFTimeInterval)] {
        var ranges: [(range: Range<Int>, start: CFTimeInterval)] = []
        var upper = text.length
        for step in steps.reversed() {
            let lower = text.textOffset(from: step.source.lowerBound) ?? text.length
            let end = min(upper, text.textOffset(from: step.source.upperBound) ?? text.length)
            if lower < end, Self.isRunning(step.start, at: now) {
                ranges.append((lower..<end, step.start))
            }
            upper = min(upper, lower)
        }
        return ranges.reversed()
    }
}
