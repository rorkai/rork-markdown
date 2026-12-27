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
        let end = first + 6 * update.words
        schedule.add(words, through: end, at: now)
        schedule.show(through: end)
        for (word, start) in starts.enumerated() where start + FadeSchedule.duration > now {
            #expect(schedule.start(at: 6 * word, now: now) == start)
        }
        let added = words.compactMap { schedule.start(at: $0, now: now) }
        #expect(added.count == words.count)
        #expect(added.allSatisfy { $0 >= now && $0 <= now + 0.25 })
        #expect(schedule.start(at: end, now: now) == nil, "Text that never faded in got a start.")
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
        testDescription: "a quote whose first link waited",
        text: "> [the",
        added: " notes](https://example.com) now",
        newText: "the notes now"
    ),
    Growth(
        testDescription: "an accent after a link",
        text: "[a](https://example.com)\u{301} swing",
        added: " grows",
        newText: " grows"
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
        testDescription: "a formula of which only the mark shows",
        text: "Let \\(",
        added: "x",
        newText: "\u{2066}x"
    ),
    Growth(
        testDescription: "a price that waits for the end of its item",
        text: "- $5",
        added: "\n- a day",
        newText: "$5\n•\ta day"
    ),
    Growth(
        testDescription: "a character reference",
        text: "Fish &amp; chips",
        added: " &amp; peas",
        newText: " & peas"
    ),
    Growth(
        testDescription: "indented code with a tab",
        text: "  ```\n\tlet width = 1\n\tlet h",
        added: "eight = 2",
        newText: "eight = 2"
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
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        pause: { _ in await suspendForever() }
    )
    func show(_ text: String) async throws -> [(text: String, source: SourceMappedText)] {
        document.update(text: text, isComplete: false)
        await document.layout.waitForLayout()
        return try document.layout.allFragments().map { fragment in
            let (shown, ranges) = try #require(document.layout.locatedRecords(of: fragment))
            let text = fragment.layout.text
            return (text, SourceMappedText(text, of: shown, ranges: ranges))
        }
    }
    let shownEnd = try await show(growth.text).compactMap(\.source.sourceEnd).max() ?? 0
    let added = try await show(growth.text + growth.added).map { element in
        let start = element.source.textOffset(from: shownEnd) ?? element.source.length
        return String(decoding: Array(element.text.utf16)[start...], as: UTF16.self)
    }
    #expect(added.joined(separator: "\n").trimmingCharacters(in: .newlines) == growth.newText)
}

/// A surface in a window that shows a growing document with a clock of its own.
@MainActor
private final class FadingDocument {
    let jobs = HeldJobs()
    let document: DocumentStorage
    let surface: MarkdownSurfaceView
    let window: UIWindow
    private var now: CFTimeInterval = 1_000_000_000

    init() throws {
        jobs.isHolding = false
        document = DocumentStorage(
            width: LayoutSample.width,
            style: TextSize.standard.style,
            schedule: jobs.schedule
        )
        window = try makeWindow()
        surface = MarkdownSurfaceView(frame: window.bounds)
        surface.currentTime = { [unowned self] in now }
        surface.fadesNewContent = true
        surface.layout = document.layout
        window.addSubview(surface)
    }

    func show(_ text: String, isComplete: Bool = false) async {
        document.update(text: text, isComplete: isComplete)
        await waitForLayout()
    }

    func waitForLayout() async {
        await document.layout.waitForLayout()
        layoutSurface()
    }

    func layoutSurface() {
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
            let layers = (layer.sublayers ?? []) + [layer.mask].compactMap(\.self)
            return layers.reduce(fades(layer) ? 1 : 0) { $0 + count($1) }
        }
        return count((view ?? surface).layer)
    }

    /// The number of views in the surface that still fade in as a whole.
    func fadingViews() -> Int {
        func count(_ view: UIView) -> Int {
            view.subviews.reduce(fades(view.layer) ? 1 : 0) { $0 + count($1) }
        }
        return count(surface)
    }

    private func fades(_ layer: CALayer) -> Bool {
        (layer.animationKeys() ?? []).compactMap(layer.animation(forKey:)).contains { fade in
            (fade as? CABasicAnimation)?.keyPath == "opacity"
                && fade.beginTime + fade.duration > now
        }
    }
}

@MainActor
@Test("Only what a document gains on screen while it streams fades in")
func onlyGainedContentFadesIn() async throws {
    let document = try FadingDocument()
    await document.show("The period of [one")
    #expect(document.fades() == 0, "The first text of a document faded in.")
    await document.show("The period of [one swing](https://example.com)")
    #expect(document.fades() > 0)

    let other = MarkdownSurfaceView(frame: document.window.bounds)
    other.fadesNewContent = true
    other.setsDocumentWidth = false
    other.layout = document.document.layout
    document.window.addSubview(other)
    other.layoutIfNeeded()
    #expect(document.fades(in: other) == 0, "Text faded in for a second view of the document.")
    other.removeFromSuperview()

    document.wait()
    document.surface.frame.size.width = 200
    await document.waitForLayout()
    #expect(document.fades() == 0, "Text faded in again at a new width.")
    document.surface.removeFromSuperview()
    document.document.update(
        text: "The period of [one swing](https://example.com) grows",
        isComplete: false
    )
    document.window.addSubview(document.surface)
    await document.waitForLayout()
    #expect(document.fades() == 0, "Text that arrived off screen faded in.")
    await document.show("The period of [one swing](https://example.com) grows with its length")
    #expect(document.fades() > 0)
    await document.show("Another document", isComplete: true)
    #expect(document.fades() == 0, "Another document in the same view faded in.")
}

/// Draws code blocks in views that show each line as it arrives.
private struct LineCountRenderer: MarkdownCodeBlockUIViewRepresentable {
    func drawsBlocks(in language: String?) -> Bool {
        true
    }

    func makeUIView(language: String?) -> UIView {
        UIView(frame: CGRect(x: 0, y: 0, width: 100, height: 10))
    }

    func append(_ code: String, to view: UIView) {
        view.frame.size.height += 40
    }
}

@MainActor
@Test("Text above a view that shows first and an image that waits for its address still fade in")
func waitingContentFadesIn() async throws {
    let document = try FadingDocument()
    document.document.layout.codeBlockRenderers = [CodeBlockRenderer(LineCountRenderer())]
    document.document.layout.setImageRenderer(ImageRenderer(BoxRenderer()))
    await document.show("The period")
    document.wait()

    document.jobs.isHolding = true
    document.document.update(
        text: "The period of a swing\n\n```\nlet width = 1\n",
        isComplete: false
    )
    document.layoutSurface()
    #expect(document.fadingViews() > 0, "The view of the code block appeared at once.")
    document.wait()
    document.jobs.isHolding = false
    document.jobs.startNext()
    await document.waitForLayout()
    #expect(document.fades() > 0, "The text above the code block appeared at once.")
    document.wait()

    let code = "The period of a swing\n\n```\nlet width = 1\n```\n\n"
    await document.show(code + "!")
    await document.show(code + "![Swing](https://exam")
    document.wait()
    await document.show(code + "![Swing](https://example.com/swing.png)")
    #expect(document.fadingViews() > 0, "The image appeared at once.")
}
