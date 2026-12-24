import Testing
import UIKit

@testable import RorkMarkdown

/// The times at which updates arrive and the number of words that each one adds.
private let updates: [[(delay: CFTimeInterval, words: Int)]] = [
    (0..<120).map { _ in (0.016, 1) },
    (0..<40).map { _ in (0.1, 5) },
    [(0, 3), (0.02, 400), (0.02, 1), (0.02, 1), (0.02, 200), (0.3, 1), (0, 2), (0, 2)],
    (0..<60).map { index in (index.isMultiple(of: 7) ? 0.4 : 0.03, index % 13) },
]

@Test(
    "Words start to fade in within a quarter of a second and in the order of the text",
    arguments: updates
)
func wordsStartInOrderAndInTime(updates: [(delay: CFTimeInterval, words: Int)]) {
    var schedule = FadeSchedule(shownEnd: 0)
    var now: CFTimeInterval = 100
    var starts: [CFTimeInterval] = []
    for update in updates {
        now += update.delay
        let first = schedule.shownEnd
        let words = (0..<update.words).map { first + 6 * $0 }
        schedule.add(words, through: first + 6 * update.words, at: now)
        for (word, start) in starts.enumerated() where start + FadeSchedule.duration > now {
            #expect(schedule.start(at: 6 * word, now: now) == start)
        }
        let added = words.compactMap { schedule.start(at: $0, now: now) }
        #expect(added.count == words.count)
        #expect(added.allSatisfy { $0 >= now && $0 <= now + 0.25 })
        starts += added
    }
    #expect(starts == starts.sorted())
}

/// Two versions of a growing text, and the words that only the second one shows.
private struct Growth: CustomTestStringConvertible {
    let testDescription: String
    let text: String
    let added: String
    let newText: String
}

private let growths = [
    Growth(
        testDescription: "bold that closes",
        text: "The **long",
        added: "** string swings",
        newText: " string swings"
    ),
    Growth(
        testDescription: "a link whose address arrives",
        text: "See [the notes](https://exam",
        added: "ple.com/notes) now",
        newText: " now"
    ),
    Growth(
        testDescription: "a link whose text waited",
        text: "See [the",
        added: " notes](https://example.com) now",
        newText: "the notes now"
    ),
    Growth(
        testDescription: "a paragraph that becomes a heading",
        text: "The period of a swing",
        added: "\n---\n\nIt grows",
        newText: "It grows"
    ),
    Growth(
        testDescription: "a list that gains an item",
        text: "- Saturday\n- Sun",
        added: "day\n- Monday",
        newText: "day\n•\tMonday"
    ),
    Growth(
        testDescription: "a task whose box shows before its text",
        text: "- [ ] ",
        added: "Saturday",
        newText: "Saturday"
    ),
    Growth(
        testDescription: "a line that ends with CRLF",
        text: "The period\r\nof a sw",
        added: "ing\r\ngrows",
        newText: "ing\u{2028}grows"
    ),
    Growth(
        testDescription: "an accent on the last letter",
        text: "A cafe",
        added: "\u{301} opens",
        newText: " opens"
    ),
    Growth(
        testDescription: "a line break in a cell",
        text: "| Day |\n| --- |\n| Saturday<br>",
        added: "Sunday |",
        newText: "Sunday"
    ),
    Growth(
        testDescription: "a formula that closes",
        text: "It is $x$ and \\(y",
        added: "^2\\) here",
        newText: " here"
    ),
    Growth(
        testDescription: "a character reference",
        text: "Fish &amp; chips",
        added: " &amp; peas",
        newText: " & peas"
    ),
    Growth(
        testDescription: "code with an empty line",
        text: "```\nlet width = 1\n\nlet h",
        added: "eight = 2\nlet area = 2\n```",
        newText: "eight = 2\nlet area = 2"
    ),
]

@MainActor
@Test("Only the text that an update adds is new, whatever its marks turn into", arguments: growths)
private func findsAddedText(growth: Growth) async throws {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    func show(_ text: String) async throws -> [(text: String, source: SourcedText)] {
        document.update(text: text, isComplete: false)
        await document.layout.laidOut()
        return try document.layout.allUnits().map { unit in
            let (shown, ranges) = try #require(document.layout.locatedRecords(of: unit))
            let text = unit.layout.text
            return (text, SourcedText(text, of: shown, ranges: ranges))
        }
    }
    let shownEnd = try await show(growth.text).compactMap(\.source.sourceEnd).max() ?? 0
    let added = try await show(growth.text + growth.added).map { unit in
        let start = unit.source.textOffset(from: shownEnd) ?? unit.source.length
        return String(decoding: Array(unit.text.utf16)[start...], as: UTF16.self)
    }
    #expect(added.joined(separator: "\n").trimmingCharacters(in: .newlines) == growth.newText)
}

/// A surface in a window that shows a growing reply with a clock of its own.
@MainActor
private final class FadingReply {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    let surface: MarkdownSurfaceView
    let window: UIWindow
    private var now: CFTimeInterval = 1_000_000_000

    init() throws {
        window = try makeWindow()
        surface = MarkdownSurfaceView(frame: window.bounds)
        surface.currentTime = { [unowned self] in now }
        surface.fadesNewContent = true
        surface.reply = document.layout
        window.addSubview(surface)
    }

    func show(_ text: String, isComplete: Bool = false) async {
        document.update(text: text, isComplete: isComplete)
        await layOut()
    }

    func layOut() async {
        await document.layout.laidOut()
        surface.setNeedsLayout()
        surface.layoutIfNeeded()
    }

    /// Lets every fade end.
    func wait() {
        now += 1
    }

    /// The number of layers that still fade in.
    func fades(in view: MarkdownSurfaceView? = nil) -> Int {
        func count(_ layer: CALayer) -> Int {
            let animations = (layer.animationKeys() ?? []).compactMap(layer.animation(forKey:))
            let fades = animations.filter { fade in
                (fade as? CABasicAnimation)?.keyPath == "opacity"
                    && fade.beginTime + fade.duration > now
            }
            let layers = (layer.sublayers ?? []) + [layer.mask].compactMap(\.self)
            return layers.reduce(fades.count) { $0 + count($1) }
        }
        return count((view ?? surface).layer)
    }
}

@MainActor
@Test("Only what a reply gains on screen while it streams fades in")
func onlyGainedContentFadesIn() async throws {
    let reply = try FadingReply()
    await reply.show("The period of")
    #expect(reply.fades() == 0, "The first text of a reply faded in.")
    await reply.show("The period of one swing")
    #expect(reply.fades() > 0)

    let other = MarkdownSurfaceView(frame: reply.window.bounds)
    other.fadesNewContent = true
    other.setsReplyWidth = false
    other.reply = reply.document.layout
    reply.window.addSubview(other)
    other.layoutIfNeeded()
    #expect(reply.fades(in: other) == 0, "Text faded in for a second view of the reply.")
    other.removeFromSuperview()

    reply.wait()
    reply.surface.frame.size.width = 200
    await reply.layOut()
    #expect(reply.fades() == 0, "Text faded in again at a new width.")
    reply.surface.removeFromSuperview()
    reply.document.update(text: "The period of one swing grows", isComplete: false)
    reply.window.addSubview(reply.surface)
    await reply.layOut()
    #expect(reply.fades() == 0, "Text that arrived off screen faded in.")
    await reply.show("The period of one swing grows with its length")
    #expect(reply.fades() > 0)
    await reply.show("Another reply", isComplete: true)
    #expect(reply.fades() == 0, "Another reply in the same view faded in.")
}
