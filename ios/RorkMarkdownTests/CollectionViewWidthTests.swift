import SwiftUI
import Testing
import UIKit

@testable import RorkMarkdown

@MainActor
@Test("A reader just above a reply still sees it after a collection view gets another width")
func readerAboveAReplyKeepsItAtANewWidth() async throws {
    let list = try await ListOfReplies()
    try await list.scroll(toRow: 1, distanceFromTop: -4)
    list.turn()

    let top = try #require(list.top(ofRow: 1))
    #expect(abs(top - list.view.contentOffset.y - 4) < 1)
}

@MainActor
@Test("A reader at the end of a collection view stays there when it gets another width")
func readerAtTheEndOfACollectionViewStaysAtANewWidth() async throws {
    let list = try await ListOfReplies()
    try await list.scroll(toRow: 5, distanceFromTop: 0)
    list.view.contentOffset.y = list.end
    list.turn()
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

/// A collection view whose rows size themselves, with a short question above each long reply.
///
/// A test turns it only once, because `docs/Testing.md` says that its cells follow only the first
/// two changes of their height in the test runner.
@MainActor
private final class ListOfReplies {
    let view: UICollectionView
    private let window: UIWindow
    private let source: UICollectionViewDiffableDataSource<Int, Int>

    init() async throws {
        window = try makeWindow()
        view = UICollectionView(
            frame: CGRect(x: 0, y: 0, width: 320, height: 640),
            collectionViewLayout: UICollectionViewCompositionalLayout.list(
                using: UICollectionLayoutListConfiguration(appearance: .plain)
            )
        )
        view.contentInsetAdjustmentBehavior = .never
        let cell = UICollectionView.CellRegistration<UICollectionViewCell, Int> { cell, _, row in
            cell.contentConfiguration = UIHostingConfiguration {
                Markdown(Self.text(ofRow: row))
            }
        }
        source = UICollectionViewDiffableDataSource(collectionView: view) {
            $0.dequeueConfiguredReusableCell(using: cell, for: $1, item: $2)
        }
        window.addSubview(view)
        window.isHidden = false
        var snapshot = NSDiffableDataSourceSnapshot<Int, Int>()
        snapshot.appendSections([0])
        snapshot.appendItems(Array(0..<6))
        await source.apply(snapshot, animatingDifferences: false)
        await settle()
    }

    private static func text(ofRow row: Int) -> String {
        guard !row.isMultiple(of: 2) else {
            return "Question \(row) about the gauge at the lake?"
        }
        let sentences = String(repeating: "The gauge was clean at the visit. ", count: 12)
        return (0..<8).map { "Paragraph \($0) of reply \(row). " + sentences }
            .joined(separator: "\n\n")
    }

    /// The largest content offset at which the collection view rests.
    var end: CGFloat {
        view.contentSize.height - view.bounds.height
    }

    private var shownSurfaces: [MarkdownSurfaceView] {
        view.visibleCells.flatMap { surfaces(in: $0) }
    }

    /// Returns the content offset of the top of a row's reply, or `nil` if the row has no cell.
    func top(ofRow row: Int) -> CGFloat? {
        view.cellForItem(at: IndexPath(item: row, section: 0)).flatMap { cell in
            surfaces(in: cell).first.map { $0.convert($0.bounds.origin, to: view).y }
        }
    }

    /// Swaps the width and the height of the collection view, as turning the phone does.
    func turn() {
        view.frame.size = CGSize(width: view.frame.height, height: view.frame.width)
        window.layoutIfNeeded()
    }

    /// Scrolls to a distance below the top of a row's reply.
    func scroll(toRow row: Int, distanceFromTop distance: CGFloat) async throws {
        view.scrollToItem(at: IndexPath(item: row, section: 0), at: .top, animated: false)
        await settle()
        view.contentOffset.y = try #require(top(ofRow: row)) + distance
        await settle()
    }

    /// Lays the window out before and after the replies on screen have their layouts.
    private func settle() async {
        window.layoutIfNeeded()
        for surface in shownSurfaces {
            await surface.reply?.laidOut()
        }
        window.layoutIfNeeded()
    }
}
