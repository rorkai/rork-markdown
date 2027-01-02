import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown
@testable import RorkMarkdownScrollView

@MainActor
@Suite("Updates of a scroll view of its own")
struct ScrollViewUpdateTests {
    @Test(
        "After any updates a list shows the same as a new one with the same rows",
        arguments: 0..<30
    )
    func listMatchesNewOne(seed: Int) async throws {
        var numbers = Numbers(state: UInt64(seed + 1))
        let size = CGSize(width: 360, height: 4_000)
        let screen = try ListScreen([], size: size)
        var rows = (1...5).map { Row(id: $0) }
        var earlier: [MarkdownDocument] = []
        for step in 1...12 {
            rows = Row.changed(rows, step: step, with: &numbers)
            let sections = rows.map(\.section)
            screen.list.apply(sections, animatingDifferences: numbers.next(3) != 0)
            screen.window.layoutIfNeeded()
            for _ in 0..<numbers.next(6) {
                screen.frames.show()
            }
            let shown = rows.flatMap(\.parts).compactMap(\.document)
            let taken = shown.filter { $0.scrollView === screen.list }
            #expect(taken.count == shown.count)
            let gone = earlier.filter { document in !shown.contains { $0 === document } }
            if !screen.frames.isWaiting {
                #expect(gone.allSatisfy { $0.scrollView == nil })
            }
            earlier = shown
        }
        let new = try ListScreen([], size: size)
        new.list.apply(rows.map { $0.copy.section })
        for screen in [screen, new] {
            screen.window.layoutIfNeeded()
            await settle(screen)
        }
        #expect(screen.list.order.count == new.list.order.count)
        for part in rows.flatMap(\.parts) {
            let frame = try #require(screen.list.frame(ofItem: part.id))
            let newFrame = try #require(new.list.frame(ofItem: part.id))
            #expect(frame == newFrame, "\(part)")
        }
        #expect(screen.list.visibleItems.map(\.id) == new.list.visibleItems.map(\.id))
        #expect(screen.backgrounds.map(\.frame) == new.backgrounds.map(\.frame))
        #expect(screen.list.documentViews.count == new.list.documentViews.count)
        #expect(screen.list.contentViews.count == new.list.contentViews.count)
    }

    @Test(
        "An id that comes again is found at any place",
        arguments: [
            ([], [1, 2, 1]), ([1, 2, 3, 4], [1, 2, 2, 3, 4]), ([1, 2, 3, 4], [1, 5, 1, 2, 3, 4]),
            ([1, 2, 3, 4], [4, 1, 2, 3, 4]), ([1, 2, 3, 4], [1, 2, 3, 4, 1]),
        ]
    )
    func repeatedIDsAreFound(earlier: [Int], ids: [Int]) throws {
        var numbered = NumberedIDs()
        _ = try numbered.update(to: earlier) { UInt64($0.base as? Int ?? 0) }
        #expect(throws: NumberedIDs.Repeated.self) {
            try numbered.update(to: ids) { _ in 9 }
        }
        #expect(numbered.ids == earlier.map(AnyHashable.init))
    }

    @Test("A document comes back from another list also if its section did not change")
    func documentComesBackFromAnotherList() async throws {
        let first = try ListScreen([])
        var sections = [1, 2].map {
            MarkdownScrollView.Section(id: $0, items: [first.item($0)])
        }
        first.list.apply(sections)
        await first.settle()
        let document = try #require(first.documents[1])
        let second = try ListScreen([], size: CGSize(width: 200, height: 600))
        second.list.apply([.init(id: 7, document: document)])
        second.window.layoutIfNeeded()
        second.show([])
        sections.append(.init(id: 3, items: [first.item(3)]))
        first.list.apply(sections)
        await first.settle()
        #expect(document.width == 340)
        let height = first.list.heights[0]
        document.append("\n\nOne more paragraph.")
        await first.settle()
        #expect(first.list.heights[0] > height + 20)
    }

    @Test(
        "An update while the list makes the view of an item shows the latest items",
        arguments: [nil, 80]
    )
    func updateWhileViewIsMade(latestHeight: CGFloat?) throws {
        let screen = try ListScreen([])
        func applyLatestItems() {
            let latest = latestHeight.map { height in
                MarkdownScrollView.Item(
                    id: 1,
                    view: BoxConfiguration(height: height, onUse: applyLatestItems),
                    estimatedHeight: 30
                )
            }
            screen.list.apply([screen.item(2)] + (latest.map { [$0] } ?? []))
        }
        let box = BoxConfiguration(height: 50, onUse: applyLatestItems)
        screen.list.apply([.init(id: 1, view: box, estimatedHeight: 30), screen.item(2)])
        screen.window.layoutIfNeeded()
        let views = screen.list.subviews.compactMap { $0 as? ContentItemView }
            .filter { !$0.isHidden }
        #expect(views.map(\.frame) == [screen.list.frame(ofItem: 1)].compactMap(\.self))
        #expect(screen.list.frame(ofItem: 1)?.height == latestHeight)
    }

    private func settle(_ screen: ListScreen) async {
        for _ in 0..<4 {
            for case let view as MarkdownSurfaceView in screen.list.subviews {
                await view.layout?.waitForLayout()
            }
            screen.window.layoutIfNeeded()
            screen.frames.showAll()
        }
    }
}

/// Numbers that look random and are the same in each run.
private struct Numbers {
    var state: UInt64

    mutating func next(_ count: Int) -> Int {
        state = state &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
        return Int((state >> 33) % UInt64(count))
    }
}

/// A section of some texts and views.
@MainActor
private struct Row {
    struct Part: CustomStringConvertible {
        let id: Int
        var words: Int
        var document: MarkdownDocument?

        var description: String {
            "\(document == nil ? "view" : "text") \(id) of \(words) words"
        }

        @MainActor var text: String {
            "Part \(id) " + String(repeating: "with words ", count: words)
        }

        @MainActor var item: MarkdownScrollView.Item {
            let margins = NSDirectionalEdgeInsets(top: 4, leading: 8, bottom: 4, trailing: 8)
            if let document {
                return .init(id: id, document: document, margins: margins)
            }
            let height = CGFloat(20 + words * 3)
            return .init(
                id: id,
                view: BoxConfiguration(height: height),
                estimatedHeight: 30,
                margins: margins
            )
        }
    }

    let id: Int
    var parts: [Part] = []
    var margin: CGFloat = 10
    var hasBackground = true

    init(id: Int) {
        self.id = id
        addPart(id * 10, words: 3, isText: true)
    }

    mutating func addPart(_ id: Int, words: Int, isText: Bool) {
        var part = Part(id: id, words: words)
        part.document = isText ? MarkdownDocument(part.text) : nil
        parts.append(part)
    }

    /// The same row with documents of its own.
    var copy: Row {
        var copy = self
        for index in copy.parts.indices where parts[index].document != nil {
            copy.parts[index].document = MarkdownDocument(parts[index].text)
        }
        return copy
    }

    var section: MarkdownScrollView.Section {
        var section = MarkdownScrollView.Section(id: id, items: parts.map(\.item))
        section.margins = .init(top: 4, leading: margin, bottom: 4, trailing: margin)
        section.background = hasBackground ? .clear() : nil
        return section
    }

    static func changed(_ rows: [Row], step: Int, with numbers: inout Numbers) -> [Row] {
        var rows = rows
        for change in 0..<(1 + numbers.next(3)) {
            let newID = 100 * step + change
            let index = numbers.next(max(1, rows.count))
            guard rows.indices.contains(index) else {
                rows.append(Row(id: newID))
                continue
            }
            let part = numbers.next(rows[index].parts.count)
            let words = 1 + numbers.next(20)
            switch numbers.next(10) {
            case 0: rows.insert(Row(id: newID), at: index)
            case 1: rows.remove(at: index)
            case 2: rows.swapAt(index, numbers.next(rows.count))
            case 3: rows.reverse()
            case 4:
                let isText = numbers.next(2) == 0
                rows[index].addPart(newID * 10, words: words, isText: isText)
            case 5 where rows[index].parts.count > 1: rows[index].parts.remove(at: part)
            case 6:
                let wasText = rows[index].parts[part].document != nil
                rows[index].parts[part].words = words
                let text = rows[index].parts[part].text
                rows[index].parts[part].document =
                    wasText && words % 2 == 0 ? nil : MarkdownDocument(text)
            case 7: rows[index].margin = CGFloat(8 + numbers.next(4) * 10)
            case 8: rows[index].hasBackground.toggle()
            case 9:
                let other = numbers.next(rows.count)
                if other != index, rows[other].parts.count > 1 {
                    rows[index].parts.append(rows[other].parts.removeFirst())
                }
            default: break
            }
        }
        return rows
    }
}

private struct BoxConfiguration: UIContentConfiguration {
    let height: CGFloat
    var onUse: () -> Void = {}

    func makeContentView() -> any UIView & UIContentView {
        onUse()
        return BoxView(self)
    }

    func updated(for state: any UIConfigurationState) -> Self {
        self
    }
}

private final class BoxView: UIView, UIContentView {
    var configuration: any UIContentConfiguration {
        didSet {
            invalidateIntrinsicContentSize()
            (configuration as? BoxConfiguration)?.onUse()
        }
    }

    init(_ configuration: BoxConfiguration) {
        self.configuration = configuration
        super.init(frame: .zero)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("BoxView is created in code only.")
    }

    override var intrinsicContentSize: CGSize {
        let height = (configuration as? BoxConfiguration)?.height ?? 0
        return CGSize(width: UIView.noIntrinsicMetric, height: height)
    }
}
