import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown
@testable import RorkMarkdownScrollView

extension MarkdownScrollView {
    /// The heights of the items from top to bottom.
    var heights: [CGFloat] {
        layout.items(in: -.infinity ..< .infinity).map(\.frame.height)
    }
}

/// The frames that a list asks for, which come 60 times a second and only when a test shows them.
@MainActor
final class ListFrames {
    private weak var list: MarkdownScrollView?
    var time: CFTimeInterval = 0
    private var actions: [@MainActor (CFTimeInterval) -> Void] = []

    init(of list: MarkdownScrollView) {
        self.list = list
        list.currentTime = { [weak self] in self?.time ?? 0 }
        list.nextFrame = { [weak self] in self?.actions.append($0) }
    }

    /// Whether the list waits for a frame.
    var isWaiting: Bool { !actions.isEmpty }

    /// Shows a frame, with a change that the app makes before the list lays out.
    func show(after change: () -> Void = {}) {
        time += 1.0 / 60
        let actions = actions
        self.actions = []
        for action in actions {
            action(time)
        }
        change()
        list?.window?.layoutIfNeeded()
    }

    /// Shows frames until the list waits for none.
    func showAll() {
        var count = 0
        while isWaiting, count < 600 {
            show()
            count += 1
        }
        #expect(!isWaiting)
    }
}

/// A scroll view with documents in a window, whose paragraphs a test finds by their numbers.
@MainActor
final class ListScreen {
    let window: UIWindow
    let list = MarkdownScrollView(frame: .zero)
    let frames: ListFrames
    private(set) var documents: [Int: MarkdownDocument] = [:]

    init(_ ids: [Int], size: CGSize = CGSize(width: 360, height: 600)) throws {
        frames = ListFrames(of: list)
        window = try makeWindow()
        window.frame = CGRect(origin: .zero, size: size)
        list.contentInsetAdjustmentBehavior = .never
        list.frame = window.bounds
        window.addSubview(list)
        window.isHidden = false
        show(ids)
    }

    static func text(_ id: Int, paragraphs: Int = 6) -> String {
        (0..<paragraphs)
            .map { "Item \(id) part \($0) with words that fill more than one line on a phone." }
            .joined(separator: "\n\n")
    }

    func show(_ ids: [Int], isComplete: Bool = false) {
        list.apply(ids.map { item($0, isComplete: isComplete) })
        window.layoutIfNeeded()
    }

    /// Returns an item with the document that a test finds by the same id.
    func item(
        _ id: Int,
        text: String? = nil,
        isComplete: Bool = false,
        configuration: MarkdownView.Configuration? = nil,
        margins: NSDirectionalEdgeInsets = .init(top: 10, leading: 10, bottom: 0, trailing: 10)
    ) -> MarkdownScrollView.Item {
        let text = text ?? Self.text(id)
        let document = documents[id] ?? MarkdownDocument(text, isComplete: isComplete)
        documents[id] = document
        return .init(
            id: id,
            document: document,
            configuration: configuration,
            margins: margins
        )
    }

    /// The backgrounds on the screen from top to bottom.
    var backgrounds: [SectionBackgroundView] {
        list.subviews.flatMap(\.subviews).compactMap { $0 as? SectionBackgroundView }
            .filter { !$0.isHidden }
            .sorted { $0.frame.minY < $1.frame.minY }
    }

    /// Waits until every document has its exact height.
    func settle() async {
        for document in documents.values {
            await document.storage?.layout.waitForLayout()
        }
        window.layoutIfNeeded()
        frames.showAll()
    }

    func scroll(to offset: CGFloat) {
        list.contentOffset.y = offset
        window.layoutIfNeeded()
    }

    /// Returns the item at the top of the screen, or below the bar there, the block at that place,
    /// and how far below the place it starts.
    func top() throws -> (item: Int, block: UInt64, distance: CGFloat) {
        for view in list.subviews.compactMap({ $0 as? MarkdownSurfaceView }) where !view.isHidden {
            let place = list.contentOffset.y + list.adjustedContentInset.top
            let top = view.convert(CGPoint(x: 0, y: place), from: list).y
            guard top < view.bounds.maxY, top >= 0, let layout = view.layout,
                let item = documents.first(where: { $0.value.storage?.layout === layout })?.key,
                let place = layout.fragments(
                    in: CGRect(x: 0, y: top, width: 1, height: 100)
                ).first
            else {
                continue
            }
            return (item, place.id.block, place.top - top)
        }
        throw NoItem()
    }

    struct NoItem: Error {}

    var restBelow: CGFloat {
        list.contentSize.height - list.contentOffset.y - list.bounds.height
    }
}
