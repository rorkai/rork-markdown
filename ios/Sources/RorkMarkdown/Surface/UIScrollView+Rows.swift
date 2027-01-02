import UIKit

/// The rows of a collection view or a table view, in the terms that both have.
///
/// Another scroll view has no rows.
extension UIScrollView {
    /// Whether the scroll view is a collection view, as a SwiftUI `List` is, or a table view.
    var isListOrTable: Bool {
        self is UICollectionView || self is UITableView
    }

    /// The number of rows in all sections.
    var numberOfRows: Int {
        (0..<numberOfRowSections).reduce(0) { $0 + rowCount(ofSection: $1) }
    }

    /// The number of sections.
    var numberOfRowSections: Int {
        (self as? UICollectionView)?.numberOfSections ?? (self as? UITableView)?.numberOfSections
            ?? 0
    }

    /// Returns the number of rows in a section that exists.
    func rowCount(ofSection section: Int) -> Int {
        (self as? UICollectionView)?.numberOfItems(inSection: section)
            ?? (self as? UITableView)?.numberOfRows(inSection: section) ?? 0
    }

    /// Returns whether an index path has a row.
    func hasRow(at indexPath: IndexPath) -> Bool {
        indexPath.section < numberOfRowSections
            && indexPath.item < rowCount(ofSection: indexPath.section)
    }

    /// Returns whether a row comes after an index path, in its section or in a later one.
    func hasRow(after indexPath: IndexPath) -> Bool {
        hasRow(at: IndexPath(item: indexPath.item + 1, section: indexPath.section))
            || (0..<numberOfRowSections).dropFirst(indexPath.section + 1)
                .contains { rowCount(ofSection: $0) > 0 }
    }

    /// The cells of rows that the scroll view holds, without a layout pass.
    ///
    /// They come from the subviews, because `visibleCells` can lay out the rows.
    var cellsOfRows: [UIView] {
        subviews.filter(\.isCellOfRow)
    }

    /// Returns the cell that the scroll view holds for a row, or `nil` if it holds none.
    func cellOfRow(at indexPath: IndexPath) -> UIView? {
        (self as? UICollectionView)?.cellForItem(at: indexPath)
            ?? (self as? UITableView)?.cellForRow(at: indexPath)
    }

    /// The cell that the scroll view holds for its last row, or `nil` if it holds none.
    ///
    /// It comes from the subviews, because a table view can lay out its rows when it looks for the cell of one.
    var cellOfLastRow: UIView? {
        let section = (0..<numberOfRowSections).last { rowCount(ofSection: $0) > 0 }
        let indexPath = section.map { IndexPath(item: rowCount(ofSection: $0) - 1, section: $0) }
        return indexPath.flatMap { last in
            cellsOfRows.first { !$0.isHidden && indexPathOfRow(in: $0) == last }
        }
    }

    /// Returns the index path of the row that a cell shows, or `nil` if it shows none.
    func indexPathOfRow(in cell: UIView) -> IndexPath? {
        if let list = self as? UICollectionView, let cell = cell as? UICollectionViewCell {
            return list.indexPath(for: cell)
        }
        if let table = self as? UITableView, let cell = cell as? UITableViewCell {
            return table.indexPath(for: cell)
        }
        return nil
    }

    /// Returns the frame of a row in the layout that the scroll view shows next, or `nil` if the index path
    /// has no row.
    func frameOfRow(at indexPath: IndexPath) -> CGRect? {
        guard hasRow(at: indexPath) else {
            return nil
        }
        return (self as? UICollectionView)?.collectionViewLayout
            .layoutAttributesForItem(at: indexPath)?.frame
            ?? (self as? UITableView)?.rectForRow(at: indexPath)
    }

    /// The height of the content in the layout that the scroll view shows next.
    var heightOfNextContent: CGFloat {
        (self as? UICollectionView)?.collectionViewLayout.collectionViewContentSize.height
            ?? contentSize.height
    }
}

extension UIView {
    /// Whether the view is a cell of a collection view or a table view.
    var isCellOfRow: Bool {
        self is UICollectionViewCell || self is UITableViewCell
    }
}
