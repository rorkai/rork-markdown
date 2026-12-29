import Testing
import UIKit

@testable import RorkMarkdown

/// The app can have moved the row before, by an update that removes a row above it and adds one at the
/// end.
@MainActor
@Test(
    "A layout pass ends if UIKit gives the cell of the reader's row to another row",
    arguments: [false, true]
)
func layoutEndsAfterAnotherRowGetsTheCell(appMovesRow: Bool) async throws {
    let list = try await ListOfTallRows()
    list.setWidth(480)
    if appMovesRow {
        await list.replaceFirstRowByNewLastRow()
    }
    try #require(list.distanceOfDocumentRowFromTop == -20)
    let moves = list.countMoves { list.shortenDocumentRow(by: 700) }
    #expect(moves <= 4)
    #expect(abs(list.distanceOfDocumentRowFromTop + 20) <= 1)
}

@MainActor
@Test("The reader stays in their row when the app moves it after it nearly left the screen")
func readerStaysInRowThatMovesLater() async throws {
    let list = try await ListOfTallRows(prefetchesCells: true)
    list.setWidth(480)
    list.shortenDocumentRow(by: 700)
    try #require(abs(list.distanceOfDocumentRowFromTop + 20) <= 1)
    await Task.yield()
    await list.replaceFirstRowByNewLastRow()
    #expect(abs(list.distanceOfDocumentRowFromTop + 20) <= 1)
}

/// A collection view with a document in one of its rows, each taller than the screen.
///
/// If it does not prefetch cells, UIKit gives a cell that leaves the screen to the next row that comes on
/// screen, in the same layout pass. The document stays in its cell, as hosted content does until SwiftUI
/// updates it.
@MainActor
private final class ListOfTallRows {
    private static let documentRow = 4
    private let view: UICollectionView
    private let layout = TallRowLayout()
    private let window: UIWindow
    private let surface = MarkdownSurfaceView()
    private let document = DocumentStorage(width: 320, style: TextSize.standard.style)
    private let source: UICollectionViewDiffableDataSource<Int, Int>

    /// Creates a collection view on screen that begins 20 points below the top of the document's row.
    init(prefetchesCells: Bool = false) async throws {
        window = try makeWindow()
        view = UICollectionView(
            frame: CGRect(x: 0, y: 0, width: 320, height: 480),
            collectionViewLayout: layout
        )
        view.contentInsetAdjustmentBehavior = .never
        view.isPrefetchingEnabled = prefetchesCells
        surface.keepsVisibleContentInPlace = true
        surface.layout = document.layout
        let cell = UICollectionView.CellRegistration<TallCell, Int> { [surface] cell, _, row in
            cell.height = nil
            if row == Self.documentRow, surface.superview == nil {
                surface.frame.size = CGSize(width: cell.bounds.width, height: 280)
                cell.contentView.addSubview(surface)
            }
        }
        source = UICollectionViewDiffableDataSource(collectionView: view) {
            $0.dequeueConfiguredReusableCell(using: cell, for: $1, item: $2)
        }
        let text = (0..<8).map { "Paragraph \($0)" }.joined(separator: "\n\n")
        document.update(text: text, isComplete: true)
        await document.layout.waitForLayout()
        layout.heights = [CGFloat](repeating: 1_000, count: 8)
        layout.heights[Self.documentRow] = 2_000
        view.contentOffset.y = layout.top(ofRow: Self.documentRow) + 20
        window.addSubview(view)
        window.isHidden = false
        var snapshot = NSDiffableDataSourceSnapshot<Int, Int>()
        snapshot.appendSections([0])
        snapshot.appendItems(Array(layout.heights.indices))
        await source.apply(snapshot, animatingDifferences: false)
        window.layoutIfNeeded()
    }

    /// The distance from the top of the screen down to the row of the document.
    var distanceOfDocumentRowFromTop: CGFloat {
        layout.top(ofRow: documentIndexPath.item) - view.contentOffset.y
    }

    private var documentIndexPath: IndexPath {
        source.indexPath(for: Self.documentRow) ?? IndexPath(item: 0, section: 0)
    }

    /// Gives the collection view and the document another width.
    func setWidth(_ width: CGFloat) {
        view.frame.size.width = width
        surface.frame.size.width = width
        surface.layoutIfNeeded()
        surface.frame.size.height = surface.intrinsicContentSize.height
        window.layoutIfNeeded()
    }

    /// Removes the first row and adds one at the end in the same update.
    func replaceFirstRowByNewLastRow() async {
        var snapshot = source.snapshot()
        snapshot.deleteItems([0])
        snapshot.appendItems([snapshot.numberOfItems + 1])
        layout.heightsAfterUpdate = layout.heights.dropFirst() + [1_000]
        await source.apply(snapshot, animatingDifferences: false)
        window.layoutIfNeeded()
    }

    /// Makes the row of the document shorter while the collection view gets shorter too, as it does while
    /// a keyboard opens.
    func shortenDocumentRow(by distance: CGFloat) {
        let cell = view.cellForItem(at: documentIndexPath) as? TallCell
        cell?.height = layout.heights[documentIndexPath.item] - distance
        view.frame.size.height -= 1
        layout.invalidateLayout()
        window.layoutIfNeeded()
    }

    /// Returns how often the content offset moves during a change of the list.
    ///
    /// The document leaves the list after 20 moves, because UIKit ends the process if they never stop.
    func countMoves(during change: () -> Void) -> Int {
        var moves = 0
        let observation = view.observe(\.contentOffset) { [unowned self] _, _ in
            MainActor.assumeIsolated {
                moves += 1
                if moves == 20 {
                    surface.removeFromSuperview()
                }
            }
        }
        change()
        observation.invalidate()
        return moves
    }
}

/// Rows from top to bottom that take the heights that their cells ask for.
///
/// The layout moves the offset by the change of each height, so the end of the row stays in place.
private final class TallRowLayout: UICollectionViewLayout {
    var heights: [CGFloat] = []

    /// The heights for the rows after an update, or `nil` if there is none.
    var heightsAfterUpdate: [CGFloat]?

    override var collectionViewContentSize: CGSize {
        CGSize(width: collectionView?.bounds.width ?? 0, height: top(ofRow: heights.count))
    }

    /// Returns the distance from the top of the content to a row, or to its end for the number of rows.
    func top(ofRow row: Int) -> CGFloat {
        heights[..<row].reduce(0, +)
    }

    override func invalidateLayout(with context: UICollectionViewLayoutInvalidationContext) {
        super.invalidateLayout(with: context)
        if context.invalidateDataSourceCounts, let heightsAfterUpdate {
            heights = heightsAfterUpdate
            self.heightsAfterUpdate = nil
        }
    }

    override func shouldInvalidateLayout(forBoundsChange newBounds: CGRect) -> Bool {
        newBounds.size != collectionView?.bounds.size
    }

    override func layoutAttributesForItem(
        at indexPath: IndexPath
    ) -> UICollectionViewLayoutAttributes? {
        let attributes = UICollectionViewLayoutAttributes(forCellWith: indexPath)
        attributes.frame = CGRect(
            x: 0,
            y: top(ofRow: indexPath.item),
            width: collectionViewContentSize.width,
            height: heights[indexPath.item]
        )
        return attributes
    }

    override func layoutAttributesForElements(
        in rect: CGRect
    ) -> [UICollectionViewLayoutAttributes]? {
        heights.indices
            .compactMap { layoutAttributesForItem(at: IndexPath(item: $0, section: 0)) }
            .filter { $0.frame.intersects(rect) }
    }

    override func shouldInvalidateLayout(
        forPreferredLayoutAttributes preferredAttributes: UICollectionViewLayoutAttributes,
        withOriginalAttributes originalAttributes: UICollectionViewLayoutAttributes
    ) -> Bool {
        preferredAttributes.size.height != originalAttributes.size.height
    }

    override func invalidationContext(
        forPreferredLayoutAttributes preferredAttributes: UICollectionViewLayoutAttributes,
        withOriginalAttributes originalAttributes: UICollectionViewLayoutAttributes
    ) -> UICollectionViewLayoutInvalidationContext {
        let context = super.invalidationContext(
            forPreferredLayoutAttributes: preferredAttributes,
            withOriginalAttributes: originalAttributes
        )
        let height = preferredAttributes.size.height
        heights[preferredAttributes.indexPath.item] = height
        context.contentOffsetAdjustment.y = height - originalAttributes.size.height
        return context
    }
}

/// A cell that can ask for another height than the one that the layout gives it.
private final class TallCell: UICollectionViewCell {
    var height: CGFloat?

    override func preferredLayoutAttributesFitting(
        _ layoutAttributes: UICollectionViewLayoutAttributes
    ) -> UICollectionViewLayoutAttributes {
        layoutAttributes.size.height = height ?? layoutAttributes.size.height
        return layoutAttributes
    }
}
