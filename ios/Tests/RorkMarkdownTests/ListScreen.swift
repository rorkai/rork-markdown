import UIKit

@_spi(TextEngine) @testable import RorkMarkdown

extension MarkdownScrollView {
    /// The heights of the items from top to bottom.
    var heights: [CGFloat] {
        layout.items(in: -.infinity ..< .infinity).map(\.frame.height)
    }
}

/// A scroll view with documents in a window, whose paragraphs a test finds by their numbers.
@MainActor
final class ListScreen {
    let window: UIWindow
    let list = MarkdownScrollView(frame: .zero)
    private(set) var documents: [Int: MarkdownDocument] = [:]

    init(_ ids: [Int], size: CGSize = CGSize(width: 360, height: 600)) throws {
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

    func show(_ ids: [Int]) {
        list.apply(ids.map { item($0) })
        window.layoutIfNeeded()
    }

    /// Returns an item with the document that a test finds by the same id.
    func item(
        _ id: Int,
        text: String? = nil,
        configuration: MarkdownView.Configuration? = nil,
        margins: NSDirectionalEdgeInsets = .init(top: 10, leading: 10, bottom: 0, trailing: 10)
    ) -> MarkdownScrollView.Item {
        let text = text ?? Self.text(id)
        let document = documents[id] ?? MarkdownDocument(text, isComplete: false)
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
