import UIKit

/// The reader's place in one scroll view, which the Markdown views that may scroll it share.
///
/// The section Keeping the reader's place in `docs/TextEngine.md` gives the rule that the views
/// follow with it.
@MainActor
final class ScrollAnchor {
    /// The content offset of the reader's place, from which the next scroll of a Markdown view
    /// starts.
    ///
    /// It can lie above the top or below the end of the content, where the offset stops.
    private var offset: CGFloat = 0

    /// Whether the reader follows the end of the content.
    ///
    /// It stays `true` while a finger holds the scroll view, although no view scrolls to the end
    /// then.
    private(set) var followsEnd = false

    /// Whether the host scrolls to the end of the content as documents grow, and the views do so only
    /// after a new width.
    var leavesEndToHost = false

    /// Whether the documents still take their heights for a new width, or UIKit still animates the scroll
    /// view to it.
    ///
    /// The documents take their exact heights for the width in several steps, and some of them only
    /// after UIKit has animated the turn. All of these steps belong to the turn.
    private(set) var isInTurn = false

    /// Whether the views keep a reader at the end there in a turn, although the host scrolls to the end
    /// otherwise.
    private var keepsEndAtNewWidth: Bool {
        isInTurn && leavesEndToHost
    }

    /// The frames after UIKit's animation in which the views still wait for heights.
    ///
    /// A very long document can take longer for all of its heights. The host has its end back after these
    /// frames then.
    private static let mostFramesAfterTurn = 30

    /// The frames that are left until the host has its end back.
    private var framesLeftInTurn = 0

    /// The largest height of the scroll view above its bottom inset since the latest frame of a turn, or 0
    /// if a reader who follows the end is above it.
    ///
    /// A keyboard can go away and come back between two frames.
    private var largestHeight: CGFloat = 0

    /// The end of the content when the reader was last at it or past it.
    ///
    /// The content can grow later, before a view has scrolled for it. A growth under a finger does
    /// not raise it, even if the scroll view is at the new end, because SwiftUI moves a `List` there
    /// for a moment before the finger moves it back (iOS 27.2 simulator, 2026-12-24).
    ///
    /// If the host scrolls to the end, a move of UIKit to a new end raises it only after a tenth of a
    /// second, because the host can undo the move and glide there itself.
    private var lastEnd: CGFloat = 0

    /// How far the scroll view was past the end of its content when the reader or the app last scrolled it.
    private var distancePastEnd: CGFloat = 0

    /// An offset at the end and the time at which the content changed there, if the host scrolls to the
    /// end and the scroll view has not been above it at a change since.
    private var earlierEnd: (offset: CGFloat, time: CFTimeInterval)?

    /// The largest offset since the reader last took hold of the scroll view.
    private var largestOffsetOfReader: CGFloat = 0

    /// Whether a scroll view that bounces back has moved to its new end as its content grew.
    private var movedToEndInBounce = false

    /// Whether the content had grown past a reader who follows the end when the last finger lifted.
    ///
    /// Only the direction in which the scroll view then decelerates tells whether they leave.
    private var isAboveEndAfterTouch = false

    /// The offset before the last move that a view made to the reader's place or UIKit made for the
    /// new height of a view's row.
    ///
    /// It is `nil` if the reader or the app has scrolled since, and once the main actor has finished
    /// the work in which the move happened.
    private var offsetBeforeMove: CGFloat?

    /// The height of the content when a scroll view last undid a move in that work, or `nil` if it
    /// undid none.
    private var heightAtUndoneMove: CGFloat?

    /// The offset from which a scroll view last went back in that work, or `nil` if it undid no move.
    private var offsetOfUndoneMove: CGFloat?

    /// The number of rows when a collection view last undid a move in that work while UIKit animated a
    /// change of the rows, or `nil` if it undid none.
    private var rowCountAtUndoneMove: Int?

    /// The number of rows of a collection view when the reader or the app last scrolled or the main actor
    /// last finished work in which the views moved, or `nil` before that.
    private var earlierRowCount: Int?

    /// Whether the app has just scrolled a collection view to its end, and UIKit can still finish that
    /// scroll.
    ///
    /// UIKit stops a scroll to a later row at the end while it has only estimated the rows. As they
    /// take their heights, it can first go to the new end and then on to the row.
    private var isScrollToEndUnfinished = false

    /// How often the app has scrolled to the end.
    private var scrollToEndCount = 0

    /// The recognizer that tells when a finger lands on the scroll view and when the last one lifts.
    private weak var touchRecognizer: TouchDownRecognizer?

    /// Whether the next change of a document takes the place from the scroll view.
    ///
    /// A new place takes it so, and so does the change after a document starts over, because no
    /// scroll by the reader or the app has set the place for the text it shows.
    private var takesNextChange = true

    /// Whether a new place waits for the heights of the documents, as ``awaitsHeights(in:)`` describes.
    ///
    /// The place is wherever the scroll view is then.
    private var isWaitingForHeights = false

    /// Whether the next frame runs the work of ``takePlaceAtNextFrame(in:)``.
    private var isPlaceScheduled = false

    /// The content offset when the place last saw the scroll view.
    ///
    /// A scroll that sets the bounds instead of the content offset reaches no observer, so a
    /// change that finds another offset takes the place from the scroll view.
    private var observedOffset: CGFloat?

    /// The offsets of a table view before each scroll that the views made in a turn.
    private var offsetsBeforeScrolls: Set<CGFloat> = []

    /// The height of the scroll view's content before the current change of its size, or `nil` if
    /// the size is not changing.
    private var heightBeforeResize: CGFloat?

    /// The offset of the scroll view's top before the current change of its content size.
    private var topBeforeResize: CGFloat = 0

    /// Whether the content size of the scroll view is changing.
    var isResizing: Bool {
        heightBeforeResize != nil
    }

    /// The place before a move of the offset, with the distance of the move.
    private struct AnchorBeforeMove {
        var distance: CGFloat
        let offset: CGFloat

        /// The offset of the scroll view before the move, which UIKit goes back to if it undoes the move.
        let offsetOfScrollView: CGFloat

        let followsEnd: Bool
        let takesNextChange: Bool
        weak var viewWithText: MarkdownSurfaceView?

        /// The frame that the row with the text had before the move, or `nil` if no row showed one.
        let rowWithText: CGRect?

        let isAnchorFromNewWidth: Bool
        let anchor: CGFloat
        let rowCount: Int
        var followedRow: IndexPath?
        let placeInRow: PlaceInRow?
        let rowsAtEnd: RowsAtEnd?
        let wait: Wait?

        /// Whether the latest move went past the end, and not by the growth of rows above the reader.
        var wentPastEnd: Bool

        /// Whether the latest move took back a scroll of the views, as UIKit can do before the content gets
        /// less height.
        var undoesScroll: Bool
    }

    /// The place before the latest move of a collection view's offset, or `nil` if the reader made
    /// the move or the content has changed its size since.
    private var anchorBeforeMove: AnchorBeforeMove?

    /// Whether a collection view has scrolled for the new heights of its rows and has not changed
    /// the size of its content since.
    var awaitsContentSize = false

    /// The growth of the rows for which the views recognized a move of the offset since the content
    /// last changed its size.
    private var recognizedGrowth: CGFloat = 0

    /// The moves of a collection view's offset in one layout pass.
    private struct MovesInPass {
        /// The content offset before the first move.
        let offset: CGFloat

        /// The sum of the moves.
        var distance: CGFloat
    }

    /// The moves that a collection view has made in one layout pass before its rows took their new heights, or
    /// `nil` if there are none.
    ///
    /// They are the moves at a new width that the views have not taken yet, and those that they recognized.
    /// A view that puts the text back does not change them, because the rows still have to grow.
    private var movesInPass: MovesInPass?

    /// Whether the views scroll to the reader's place or to the end again when the content changes its height.
    ///
    /// A table view also reports a size that is the same as before, which does not count. New rows below the
    /// reader end the wait, because the views then no longer scroll to the end.
    var scrollsAfterContentGrows = false

    /// When the views were last asked to scroll to the end, or `nil` if one of them has scrolled since.
    private var returnToEndTime: CFTimeInterval?

    /// The longest time that the views wait for a list to come back from past its end.
    ///
    /// UIKit's animation back to the end takes a quarter of a second (iOS 26.5 simulator, 2026-12-31). An app
    /// can also keep a list past its end on purpose, and a display link must not run for as long as it does.
    private static let longestReturnToEnd: CFTimeInterval = 0.5

    /// Whether a list or a table view has taken a new width and the main actor has not finished
    /// that work.
    ///
    /// A reader at the end then follows every change of the content's height. A row can get another
    /// cell for the new width, and that cell can measure its document twice before it is on screen,
    /// first at an estimated height and then at the exact one (iOS 27.2 simulator, 2026-12-26). The
    /// content takes both heights, but no view on screen changes its own, so none would scroll.
    private(set) var isSettlingAtNewWidth = false

    /// Whether the views also scroll to the end when the app adds other content, such as a row of
    /// buttons below a finished document.
    ///
    /// They do so once a document has got more text or has ended. In a collection view or a table view, a
    /// document that has got another text while the reader was at the end counts too, and so does a new row
    /// below the reader with a document that is still open. In a collection view, an open document also counts
    /// if it takes the place of the one in a row on screen. A touch in the scroll view ends it. A section that
    /// opens under a tap and a feed that loads its next page therefore stay in place.
    private var followsOtherContent = false

    /// The rows of a collection view or a table view whose reader came to its end, with the first text on
    /// screen if a view showed one by then.
    private struct RowsAtEnd {
        let count: Int
        weak var view: MarkdownSurfaceView?
        weak var document: DocumentLayout?
        let distanceFromTop: CGFloat
    }

    /// The rows when the reader was last at the end, or `nil` if the place has left it since and the list
    /// has another number of rows.
    ///
    /// UIKit can move the offset away from the end for a row above the reader before it reports the new size
    /// of the content. The reader still follows the end then.
    private var rowsAtEnd: RowsAtEnd?

    /// The time in which a list opens at its end and its rows still take their heights.
    private struct Opening {
        /// The number of rows when the app first scrolled to the end, or `nil` before that.
        var rowCount: Int?

        /// Whether the last row has been on screen.
        var hasShownLastRow = false

        /// A document in the last row, or `nil` if it shows none.
        weak var lastDocument: DocumentLayout?

        var isOver = false
    }

    /// The opening of the list, which is over once a document grows or the reader takes hold.
    ///
    /// It is also over once the app adds or removes rows or replaces the last one. If it replaces a row above, a
    /// reader at the end stays there, and the last row stays where it is on screen.
    private var opening = Opening()

    /// The wait of a reader who stays where they are until a document grows, and follows the end then.
    private struct Wait {
        /// The documents that were there when the wait began.
        ///
        /// SwiftUI can give a document another view, so the views would not tell that.
        private let documents = NSHashTable<DocumentLayout>.weakObjects()

        /// Whether the wait goes on while these documents grow, because something else than a growing document or a
        /// new row has made the content too tall for the screen.
        var endsOnlyWithLaterDocument = false

        /// Creates a wait that begins with the documents that some views show.
        @MainActor
        init(views: NSHashTable<MarkdownSurfaceView>) {
            for view in views.allObjects {
                documents.add(view.layout)
            }
        }

        /// Returns whether the wait ends when a document grows.
        func ends(withGrowthOf document: DocumentLayout?) -> Bool {
            !endsOnlyWithLaterDocument || !documents.contains(document)
        }
    }

    /// The wait of the reader, or `nil` if they follow the end already or are above it for good.
    ///
    /// They wait where the end was before the app added rows with finished documents below it. They also wait
    /// while all of the content fits on the screen. Its top is its end too then, but the reader has not chosen the
    /// end. If other content makes it too tall, they no longer follow the end, and only a document that came later
    /// takes them there.
    private var wait: Wait?

    /// Whether the views scroll to the end when the content of a table view changes its height.
    private var followsContentHeight: Bool {
        followsOtherContent || scrollsAfterContentGrows || awaitsRowHeight
    }

    /// Whether the list opens at its end while a row is about to take another height.
    ///
    /// The views can have scrolled to the end before that. SwiftUI measures a document before it has its lines,
    /// for example, and the row takes the rest of the height two layout passes after the document. No document
    /// changes then.
    private var awaitsRowHeight: Bool {
        followsEnd && !opening.isOver && views.allObjects.contains { $0.awaitsRowHeight }
    }

    /// Notes the rows with which a list opens at its end, and ends the opening once it has others.
    ///
    /// A new row with a finished document does not take the reader along, and neither does its height. After
    /// `reloadData`, all cells take their heights again, so a late height does not tell whose it is.
    private func noteOpening(of scrollView: UIScrollView) {
        guard !opening.isOver, followsEnd || opening.rowCount != nil, scrollView.isListOrTable
        else {
            return
        }
        let rowCount = scrollView.numberOfRows
        opening.isOver = followsOtherContent || rowCount != opening.rowCount ?? rowCount
        opening.rowCount = rowCount
        guard !opening.isOver, let cell = scrollView.cellOfLastRow else {
            return
        }
        let documents = views.allObjects.filter { $0.enclosingCell === cell }.compactMap(\.layout)
        if opening.hasShownLastRow {
            opening.isOver =
                documents.isEmpty
                ? opening.lastDocument != nil
                : !documents.contains { $0 === opening.lastDocument }
        } else {
            opening.hasShownLastRow = true
            opening.lastDocument = documents.first
        }
    }

    /// Where the first visible cell of a table view was at some moment.
    private struct FirstCell {
        /// The cell, or `nil` if no cell was in the visible area.
        weak var cell: UITableViewCell?
        let top: CGFloat
        let contentHeight: CGFloat

        /// Notes where the first visible cell is.
        @MainActor
        init(of table: UITableView) {
            cell = ScrollAnchor.firstCell(in: table)
            top = (cell?.frame.minY ?? 0) - table.bounds.minY
            contentHeight = table.contentSize.height
        }

        /// Returns whether the cell is where UIKit leaves it when the content changes its height.
        ///
        /// That is the same place on screen. If the content gets shorter after a view has scrolled
        /// to its end, UIKit moves the cell by the height that the content lost (iOS 27.2 simulator,
        /// 2026-12-24).
        @MainActor
        func isInPlace(in table: UITableView) -> Bool {
            guard let cell, cell.superview === table else {
                return false
            }
            let move = cell.frame.minY - table.bounds.minY - top
            let growth = table.contentSize.height - contentHeight
            return abs(move) < 1 || abs(move + growth) < 1
        }
    }

    /// What the views note about a table view from the first change of its content until it has laid
    /// out its rows, for a reader who followed the end before.
    private struct PendingLayout {
        /// The first visible cell before the change and after each scroll of the views since then.
        var firstCells: [FirstCell]

        /// The offset at which the table view last reported a move that put its first visible row out
        /// of place, or `nil` if it reported none.
        var offsetWithRowOutOfPlace: CGFloat?

        /// Whether the views followed the height of the content when one of the changes began.
        var followedHeight = false
    }

    /// The layout of the rows that the views wait for, or `nil` if the content of the table view has
    /// not changed in the current work of the main actor.
    private var pendingLayout: PendingLayout?

    /// Whether the views follow the height of the content, or followed it when it changed earlier in
    /// the current work of the main actor.
    private var hasFollowedHeight: Bool {
        followsContentHeight || pendingLayout?.followedHeight == true
    }

    /// Whether a table view lays out its rows right after the views scrolled it to its new end.
    private var isPerformingLayoutAfterScroll = false

    /// Whether a Markdown view scrolls the scroll view.
    private var isScrolling = false

    /// Whether UIKit itself started the animation that scrolls the scroll view, or `nil` if none runs
    /// or the views cannot tell yet.
    private var isAnimationOfUIKit: Bool?

    /// Whether the animation that scrolls the scroll view began outside its content and has not made a step
    /// since, or `nil` if none runs.
    ///
    /// Only UIKit starts one there. The next step can be one of an app's scroll that has taken its place.
    private var isNewReturnOfUIKit: Bool?

    /// UIKit's scroll back to the end or to the top of a collection view with shorter content.
    ///
    /// It takes 0.3 seconds and follows a cosine (iOS 26.5 simulator, 2026-12-30).
    struct ReturnToEdge {
        let startTime: TimeInterval
        var start: CGFloat

        /// The offset at the end or at the top of the content.
        var edge: CGFloat

        /// The offset after the latest step.
        var offset: CGFloat

        /// Whether the content has changed its height and the offset has not moved since.
        var hasContentChanged = false

        /// Returns whether the offset is farther than UIKit gets within two frames after a time.
        ///
        /// An animated scroll of the app that takes the place of this one and goes farther is faster.
        /// UIKit does not report that it began.
        func isOvertaken(at time: TimeInterval) -> Bool {
            let progress = min(1, (time - startTime + 1.0 / 30) / 0.3)
            let farthest = start + (edge - start) * (1 - cos(.pi * progress)) / 2
            return start > edge ? offset < farthest - 1 : offset > farthest + 1
        }

        /// Moves the scroll by the height that rows above the reader gained.
        mutating func move(by distance: CGFloat) {
            start += distance
            edge += distance
            offset += distance
        }
    }

    /// The first and the last row on screen of a collection view, or the first one of a table view, at one moment.
    ///
    /// After `reloadData`, a collection view puts the last row back and a table view the first one. If a row
    /// between the two gets another height, a collection view can keep the first one in place instead (iOS 26.5
    /// and 27.2 simulators, 2027-01-01). It is a class, because a list can estimate rows twice while the same
    /// rows stay in place.
    @MainActor
    private final class RowsOnScreen {
        /// A row, and the top of its cell in the content.
        @MainActor
        final class Row {
            let indexPath: IndexPath
            let top: CGFloat
            private(set) weak var cell: UIView?

            /// Notes the row that a cell shows, or returns `nil` if the cell has no index path.
            init?(in cell: UIView, of scrollView: UIScrollView) {
                guard let indexPath = scrollView.indexPathOfRow(in: cell) else {
                    return nil
                }
                self.indexPath = indexPath
                self.cell = cell
                top = cell.frame.minY
            }

            /// Returns the frame of the cell, or `nil` if the scroll view does not show it or its top has moved in
            /// the content.
            func frame(in scrollView: UIScrollView) -> CGRect? {
                guard let cell, !cell.isHidden, cell.superview === scrollView else {
                    return nil
                }
                let frame = cell.frame
                return frame.minY == top ? frame : nil
            }
        }

        /// The rows from the top.
        private(set) var rows: [Row]

        /// The content offset when the place last looked at the rows.
        private var offset: CGFloat

        /// Whether the scroll view has a row above the first one.
        private let hasRowAbove: Bool

        /// Whether the scroll view has a row below the last one, and the height of the content at that moment.
        private var hasRowBelow: Bool
        private var contentHeight: CGFloat

        /// Whether the scroll view has got `reloadData` since.
        var isBeforeReload = false

        init(rows: [Row], of scrollView: UIScrollView) {
            self.rows = rows
            offset = scrollView.contentOffset.y
            hasRowAbove = rows.first.map { $0.indexPath != IndexPath(item: 0, section: 0) } ?? false
            hasRowBelow = rows.last.map { scrollView.hasRow(after: $0.indexPath) } ?? false
            contentHeight = scrollView.contentSize.height
        }

        /// Notes the rows, or none if one of them has a cell without an index path.
        ///
        /// Only two cells are asked for their index paths, because the search for one is slow.
        convenience init(of scrollView: UIScrollView) {
            let bounds = scrollView.bounds
            var first: (cell: UIView, top: CGFloat)?
            var last: (cell: UIView, top: CGFloat)?
            for cell in scrollView.subviews where !cell.isHidden {
                let frame = cell.frame
                guard frame.intersects(bounds), cell.isCellOfRow else {
                    continue
                }
                if first.map({ frame.minY < $0.top }) ?? true {
                    first = (cell, frame.minY)
                }
                if last.map({ frame.minY >= $0.top }) ?? true {
                    last = (cell, frame.minY)
                }
            }
            var cells = [first?.cell]
            if scrollView is UICollectionView, first?.cell !== last?.cell {
                cells.append(last?.cell)
            }
            let rows = cells.compactMap { $0.flatMap { Row(in: $0, of: scrollView) } }
            self.init(rows: rows.count == cells.count ? rows : [], of: scrollView)
        }

        /// Returns another note of the same rows at the same places.
        func copy(in scrollView: UIScrollView) -> RowsOnScreen {
            let copy = RowsOnScreen(rows: rows, of: scrollView)
            copy.offset = offset
            return copy
        }

        /// Takes the content offset of a scroll view that still shows the same rows first and last, each with its top
        /// at the same place in the content, and returns whether it does.
        ///
        /// The views ask several times in a frame while a text grows, so this must not look for an index path, and
        /// it counts rows only if the content has another height.
        func follow(_ scrollView: UIScrollView) -> Bool {
            let bounds = scrollView.bounds
            guard !isBeforeReload, let last = rows.last, let lastFrame = last.frame(in: scrollView),
                let firstFrame = rows.first?.frame(in: scrollView),
                firstFrame.maxY > bounds.minY, firstFrame.minY <= bounds.minY || !hasRowAbove
            else {
                return false
            }
            if scrollView is UICollectionView {
                if scrollView.contentSize.height != contentHeight {
                    contentHeight = scrollView.contentSize.height
                    hasRowBelow = scrollView.hasRow(after: last.indexPath)
                }
                guard lastFrame.minY < bounds.maxY, lastFrame.maxY >= bounds.maxY || !hasRowBelow
                else {
                    return false
                }
            }
            offset = bounds.minY
            return true
        }

        /// What has become of the cell of the last row, which stays on screen for a reader at the end.
        enum LastCell {
            case shown, lost

            /// The collection view lays out its cells and has not come to this one yet, so it does not tell its
            /// index path (iOS 27.2 simulator, 2027-01-01).
            case inLayout
        }

        /// Returns what has become of the cell of the last row.
        ///
        /// `reloadData` takes its index path too, but it also hides the cell or takes it out of the list.
        func lastCell(in scrollView: UIScrollView) -> LastCell {
            guard let row = rows.last else {
                return .shown
            }
            guard let cell = row.cell else {
                return .lost
            }
            if let indexPath = scrollView.indexPathOfRow(in: cell) {
                return indexPath == row.indexPath ? .shown : .lost
            }
            let isInLayout =
                scrollView is UICollectionView && !cell.isHidden && cell.superview === scrollView
            return isInLayout ? .inLayout : .lost
        }

        /// Returns whether the app has removed the last of the rows.
        func isLastRowMissing(in list: UICollectionView) -> Bool {
            !rows.isEmpty && !list.hasRow(at: rows[rows.count - 1].indexPath)
        }

        /// Removes the rows that the app has removed.
        func removeMissingRows(in list: UICollectionView) {
            rows.removeAll { !list.hasRow(at: $0.indexPath) }
        }

        /// Returns whether a row is now at the same place on screen as one of these was.
        func isInPlace(_ row: Row, in scrollView: UIScrollView) -> Bool {
            rows.contains {
                $0.indexPath == row.indexPath && isInPlace($0, at: row.top, in: scrollView)
            }
        }

        /// Returns whether the layout of a collection view has one of the rows at the same place on screen as
        /// before.
        func isOneInPlace(in list: UICollectionView) -> Bool {
            rows.contains { row in
                list.frameOfRow(at: row.indexPath).map { isInPlace(row, at: $0.minY, in: list) }
                    ?? false
            }
        }

        private func isInPlace(_ row: Row, at top: CGFloat, in scrollView: UIScrollView) -> Bool {
            abs(top - scrollView.contentOffset.y - (row.top - offset)) < 1
        }
    }

    /// The rows on screen before a list moved its offset up to the end of its estimated rows, or `nil` if it has
    /// moved since or two frames have passed.
    ///
    /// They are empty if the app has removed the last one, because UIKit then puts no row back.
    private var rowsBeforeEstimates: RowsOnScreen?

    /// The rows on screen after the latest move of a reader who follows the end, as the last ones, and before
    /// them those of which UIKit can still put one back after `reloadData`.
    private var rowsOfReaderAtEnd: [RowsOnScreen] = []

    /// How often UIKit has put a row back since the latest call of `reloadData`, or in a collection view since
    /// its content took the latest height.
    private var movesAfterReload = 0

    /// The height of the content of a collection view when UIKit last put a row back, or `nil` if its next move
    /// is the first one.
    private var heightAfterReload: CGFloat?

    /// The number of those moves that count as UIKit's.
    ///
    /// UIKit makes one or two in a table view, and a collection view has another height before each of them
    /// (iOS 26.5 and 27.2 simulators, 2027-01-01).
    private static let largestMoveCountAfterReload = 4

    /// The offset to which UIKit has put a row back, until the views scroll again.
    private var offsetAfterReload: CGFloat?

    /// The offset to which a table view has moved after `reloadData` without a row on screen there, or `nil` if
    /// the place knows who has moved it.
    private var offsetWithoutRows: CGFloat?

    /// UIKit's scroll back to the end or to the top that runs, or `nil` if none does.
    private var returnOfUIKit: ReturnToEdge?

    /// An animated scroll of the app, and the end that the content had when it began.
    private struct AnimatedScroll {
        /// The offset of that end, which moves with the rows on screen.
        var end: CGFloat

        /// The number of rows that the list had.
        let rowCount: Int

        /// The first cell on screen after the latest step, or `nil` if there was none.
        weak var cell: UIView?

        /// The row of that cell.
        var indexPath: IndexPath?

        /// Where that cell began in the content.
        var top: CGFloat = 0
    }

    /// The animated scroll of the app that the views watch, or `nil` if they watch none.
    private var animatedScroll: AnimatedScroll?

    /// Whether the views look in the next frame whether ``animatedScroll`` has stopped.
    private var isWaitingForAnimatedScroll = false

    /// The width of the scroll view that the place belongs to, or `nil` for a new place.
    private var width: CGFloat?

    /// The width of the content that the place belongs to.
    private var contentWidth: CGFloat = 0

    /// Whether the content of a stack has got another width and the scroll view has then moved above the
    /// end.
    ///
    /// That is a scroll by the reader or the app if the scroll view does not get another width too.
    private var isAboveEndBeforeNewWidth = false

    /// The height of the scroll view that the place belongs to.
    private var height: CGFloat = 0

    /// The height of the scroll view above its bottom inset that the place belongs to.
    private var heightAboveInset: CGFloat = 0

    /// Whether a list or a table view was at the end of its content when the place last saw it at
    /// ``width``, or `nil` if all of the content fits.
    private var wasAtEnd: Bool?

    /// The adjusted bottom inset of a list or a table view when the place last saw it at ``width``, or
    /// `nil` if all of the content fits.
    private var bottomInset: CGFloat?

    /// The value of ``bottomInset`` before the latest new width.
    private var bottomInsetAtEarlierWidth: CGFloat?

    /// The distance from the top of the scroll view down to the place before the latest new width.
    ///
    /// It is the height of the bar that covered the top of a collection view. It is also more than 0
    /// after an earlier new width that made the content below the place too short to scroll the
    /// place to the top.
    private(set) var distanceAtEarlierWidth: CGFloat = 0

    /// The Markdown view at the place before the latest new width, or the first one below it, or `nil`
    /// if there was none on screen, or if the reader or the app has scrolled since.
    ///
    /// A scroll by the reader counts only after the first frame of the turn. UIKit makes the next step of a fling
    /// before that frame (iOS 27.2 simulator, 2027-01-01), and the text still has to slide to its place then.
    private(set) weak var viewAtEarlierWidth: MarkdownSurfaceView?

    /// Whether the content of a list or a table view did not fit on the screen before the latest new
    /// width, so that its end was at the bottom for a reader there.
    var filledScreenAtEarlierWidth: Bool {
        bottomInsetAtEarlierWidth != nil
    }

    /// The Markdown view whose text the place moves with, or `nil` if the place is an offset.
    ///
    /// After a collection view took a new width, its rows take their heights in several steps, and
    /// each step can move the view in its row. Other content of the row can move it too when it gets
    /// taller or shorter.
    ///
    /// After the app scrolls to a message, the row above it can come on screen for a moment, because
    /// UIKit moves the offset up when the message is shorter than estimated. The row above then takes
    /// its own exact height, which moves the message.
    ///
    /// The place moves with the text until one of these happens:
    ///
    /// - The reader or the app scrolls.
    /// - The views return to the end.
    /// - The app adds or removes rows.
    /// - UIKit gives the cell to another row as the views follow its row off the screen.
    /// - The document gets more text and does not end.
    ///
    /// The last text arrives below the reader, and the cell centers the taller document until it takes the
    /// height. A place that still moved with the text would go up and back in every update. The update that
    /// ends the document does not count, because an app can add a row of buttons with it. The cell centers
    /// them too, and an offset taken then would be wrong once the cell has its height.
    private weak var viewWithText: MarkdownSurfaceView?

    /// Whether the text that the place moves with is the one that the scroll view kept in place at its latest
    /// new width.
    private var isTextFromNewWidth: Bool {
        viewWithText?.layout?.isAnchorFromNewWidth ?? false
    }

    /// The height of the bar at the top of a collection view when the place last saw it at ``width``,
    /// or 0 for any other scroll view.
    private var barHeightAtWidth: CGFloat = 0

    /// The value of ``barHeightAtWidth`` before the latest new width.
    private var barHeightAtEarlierWidth: CGFloat = 0

    /// The distance that the place has moved down with its text since a collection view got a new width
    /// that the place has not taken yet.
    ///
    /// Rows above can push the text off the screen by then, and the place follows it. The line starts
    /// the turn where it was before that.
    private var distanceMovedAtOtherWidth: CGFloat = 0

    /// The distance by which UIKit moved the offset up to the end of the content while a collection
    /// view takes a new width, or 0 if it did not.
    ///
    /// The visible area is taller then, but the rows still have their old heights. UIKit moves the
    /// offset back down by this distance once they have taller ones (iOS 26.5 and 27.2 simulators,
    /// 2026-12-27).
    private var distanceMovedToEarlyEnd: CGFloat = 0

    /// A move of UIKit from a place above the end to the new end of a collection view that got taller.
    private struct MoveToNewEnd {
        let distance: CGFloat
        let time: CFTimeInterval
    }

    /// The latest move to a new end, or `nil` if the reader or the app has scrolled since.
    ///
    /// The place is the new end then, and a reader there follows it. A keyboard that is about to turn with
    /// the phone also makes the collection view taller, up to a tenth of a second before the new width
    /// (iOS 27.2 simulator, 2026-12-29). The reader did not come to the end then.
    private var moveToNewEnd: MoveToNewEnd?

    /// The value of ``moveToNewEnd`` if a new width takes the move back.
    private var moveBeforeTurn: MoveToNewEnd? {
        moveToNewEnd.flatMap { CACurrentMediaTime() - $0.time < 1 ? $0 : nil }
    }

    /// Whether the reader followed the end of the content when the scroll view got its latest new
    /// width.
    private(set) var followedEndAtEarlierWidth = false

    /// Returns the height of the bar that covers the top of a collection view or a table view, or 0 for any
    /// other scroll view.
    private static func barHeight(of scrollView: UIScrollView) -> CGFloat {
        scrollView.isListOrTable ? scrollView.adjustedContentInset.top : 0
    }

    /// Returns the height of the bars that cover the text above the reader's place.
    ///
    /// The reader sees no text behind a bar, so the place is the first line below it. Before a list takes a new
    /// width, its rows still have their earlier places. The bar then counts with the height that it had at the
    /// earlier width, because a status bar can get another one when the phone turns.
    func barHeightAbovePlace(in scrollView: UIScrollView) -> CGFloat {
        scrollView.isListOrTable && isAtOtherWidth(than: scrollView)
            ? barHeightAtWidth : scrollView.adjustedContentInset.top
    }

    /// Returns the content offset at which the text that the place moves with is where it belongs.
    private func offset(
        ofTextIn view: MarkdownSurfaceView,
        in scrollView: UIScrollView
    ) -> CGFloat {
        view.offsetOfScrollAnchor(in: scrollView) + nextMoveOfRow(with: view, in: scrollView)
            - barHeightAbovePlace(in: scrollView)
    }

    /// Returns the distance by which a table view in a turn will move the row with a view down in its next
    /// layout pass.
    ///
    /// A table view knows the new places of its rows before it moves the cells there. A scroll to the
    /// earlier place could show other rows, and the cell would go to one of them.
    private func nextMoveOfRow(
        with view: MarkdownSurfaceView,
        in scrollView: UIScrollView
    ) -> CGFloat {
        guard scrollView is UITableView, isInTurn, !followsEnd, let cell = view.enclosingCell,
            let indexPath = scrollView.indexPathOfRow(in: cell),
            let row = scrollView.frameOfRow(at: indexPath)
        else {
            return 0
        }
        return row.minY - cell.frame.minY
    }

    /// The number of rows in the collection view when the place started to move with its text.
    private var rowCount = 0

    /// The row with the text of the place if the views followed it off the screen in the current work of
    /// the main actor, or `nil` if they have not done so since the place started to move with the text.
    private var followedRow: IndexPath?

    /// A place in a row that is not in a document, but in the space above, between or below the documents of
    /// the row.
    ///
    /// In a row without a Markdown view, the space is the whole row.
    private struct PlaceInRow {
        /// The cell of the row, which UIKit can replace while the scroll view takes a new width.
        weak var cell: UIView?

        var indexPath: IndexPath

        /// The number of rows in the scroll view when the views last returned to the row.
        var rowCount: Int

        /// Whether the row holds documents.
        var hasDocuments: Bool

        /// A document in the row, which tells the row from another one that got its cell.
        weak var document: DocumentLayout?

        /// The number of documents in the row that end above the place.
        let documentsAbove: Int

        /// The space that holds the place, from the top of the row.
        var space: Range<CGFloat>

        /// The part of the space that lies above the visible area.
        var partAbove: CGFloat

        /// The distance of the row from the top of the visible area, if it starts below it.
        var distanceFromTop: CGFloat

        /// The height of the bar that covered the top of the scroll view at the earlier width.
        var earlierBarHeight: CGFloat

        /// The top of the row when the views last returned to it.
        var top: CGFloat

        /// The height of the row when the views last returned to it.
        var height: CGFloat

        /// The content offset when the views last returned to the row, which the end of the content can
        /// keep above the place.
        var offset: CGFloat

        /// The height of the content in the layout when the views last returned to the row.
        var contentHeight: CGFloat
    }

    /// The place in the row that the reader saw first before the collection view or the table view took a new
    /// width.
    ///
    /// It is `nil` if the visible area began in a document or the reader followed the end. It ends with the
    /// turn, or earlier if the reader or the app scrolls.
    private var placeInRow: PlaceInRow?

    /// Whether the place has looked for ``placeInRow`` since the collection view got its latest width.
    private var hasLookedForPlaceInRow = false

    /// The line of text that a turn kept below the bar.
    private struct LineInTurn {
        /// The view with the text.
        weak var view: MarkdownSurfaceView?

        /// The distance from the lower edge of the bar down to the document, or 0 if the edge is in it.
        let distance: CGFloat
    }

    /// The line of text that the latest turn with such a line kept, or `nil` if no turn kept one.
    ///
    /// The bar can get another height just before the next turn. UIKit then moves the offset by as much, and
    /// the reader sees the same line below the bar. The next turn therefore compares the place of the line, and
    /// a move of the offset does not forget it.
    private var lineInTurn: LineInTurn?

    /// The Markdown views that share the place.
    private let views = NSHashTable<MarkdownSurfaceView>.weakObjects()

    /// The observations of a list for the time of a turn, in which it can have no Markdown view.
    private var observationsInTurn: [NSKeyValueObservation] = []

    /// The bounds of the scroll view to which the anchors of the views that rest in hidden cells last
    /// moved.
    private var boundsOfRestingViews: CGRect?

    private static let anchors = NSMapTable<UIScrollView, ScrollAnchor>.weakToWeakObjects()

    /// Returns the place that the Markdown views in `scrollView` share.
    ///
    /// The views hold the place, so it lasts while one of them shows in the scroll view, and for two frames
    /// more after the last cell with one has left. A turn holds it until the turn ends.
    static func shared(by scrollView: UIScrollView) -> ScrollAnchor {
        if let anchor = anchors.object(forKey: scrollView) {
            return anchor
        }
        let anchor = ScrollAnchor()
        anchors.setObject(anchor, forKey: scrollView)
        return anchor
    }

    /// Adds a Markdown view in `scrollView`, which then moves its anchor when the reader takes
    /// hold of the scroll view.
    ///
    /// UIKit can replace all cells before the views in them have scrolled to the end, so the new view does
    /// that too if no view has done it yet.
    ///
    /// - Parameters:
    ///   - view: The Markdown view.
    ///   - scrollView: The scroll view that encloses `view`, which tells the place from then on
    ///     when a touch lands in it.
    func add(_ view: MarkdownSurfaceView, in scrollView: UIScrollView) {
        views.add(view)
        if followsEnd, let returnToEndTime,
            CACurrentMediaTime() - returnToEndTime < Self.longestReturnToEnd
        {
            view.returnToScrollAnchor()
        }
        let recognizers = scrollView.gestureRecognizers ?? []
        let recognizer =
            recognizers.lazy.compactMap({ $0 as? TouchDownRecognizer }).first
            ?? TouchDownRecognizer()
        recognizer.onTouchDown = { [weak self, weak scrollView] _ in
            if let scrollView {
                self?.readerTookHold(in: scrollView)
            }
        }
        recognizer.onTouchUp = { [weak self, weak scrollView] in
            if let self, let scrollView {
                readerLetGo(of: scrollView)
            }
        }
        touchRecognizer = recognizer
        if recognizer.view !== scrollView {
            scrollView.addGestureRecognizer(recognizer)
        }
    }

    /// Removes a Markdown view that leaves the scroll view or stops scrolling it.
    ///
    /// Once the last view stops, a table view that waits for ``layoutRows(of:)`` keeps its offset.
    /// A view that only leaves with its cell does not change that. If all other views rest in hidden
    /// cells, one of them watches the scroll view again.
    ///
    /// `reloadData` can take every cell out of a table view before the next layout pass asks for new ones
    /// (iOS 27.2 simulator, 2026-12-31). The place stays for the views in those cells.
    func remove(_ view: MarkdownSurfaceView) {
        views.remove(view)
        stopMovingWithText(of: view)
        if views.allObjects.isEmpty, view.enclosingCell != nil {
            NextFrame.main.schedule {
                NextFrame.main.schedule {
                    withExtendedLifetime(self) {}
                }
            }
        }
        if !isWatched(byOtherThan: view) {
            views.anyObject?.setNeedsLayout()
        }
        if !view.keepsVisibleContentInPlace || view.leavesEndToHost, views.allObjects.isEmpty {
            pendingLayout = nil
        }
    }

    /// Forgets the place if no view may scroll any more because the host does, also in the rest of a turn.
    ///
    /// A view can take part again in the same turn. The next change then takes the place from the scroll view.
    func hostTookScrolling() {
        guard views.anyObject == nil else {
            return
        }
        observationsInTurn = []
        placeInRow = nil
        followsEnd = false
        takesNextChange = true
    }

    /// Takes the place from the scroll view when the reader takes hold of it by a touch or by
    /// starting a selection, and moves the anchor of every Markdown view to that place.
    func readerTookHold(in scrollView: UIScrollView) {
        isAboveEndAfterTouch = false
        movedToEndInBounce = false
        followsOtherContent = false
        opening.isOver = true
        rowsBeforeEstimates = nil
        pendingLayout = nil
        takeUnobservedScroll(in: scrollView)
        largestOffsetOfReader = scrollView.contentOffset.y
        take(from: scrollView)
        observedOffset = scrollView.contentOffset.y
        for view in views.allObjects {
            view.readerTookHold()
        }
    }

    /// Returns to the end in the next layout pass if the content grew under the last finger and the
    /// reader did not leave the end.
    ///
    /// No view scrolls if the reader is still at the end. A scroll while text is selected would end
    /// following, although the document has not changed.
    private func readerLetGo(of scrollView: UIScrollView) {
        let end =
            leavesEndToHost && !keepsEndAtNewWidth
            ? scrollView.contentOffset.y : Self.end(of: scrollView, growth: 0)
        isAboveEndAfterTouch = scrollView.contentOffset.y < end - 1
        if isAboveEndAfterTouch {
            returnToEnd()
        } else {
            lastEnd = end
        }
    }

    /// Returns whether a finger is on the scroll view.
    ///
    /// UIKit ends the tracking of a finger that starts a selection before the text is selected.
    private func isTouched(_ scrollView: UIScrollView) -> Bool {
        scrollView.isTracking || touchRecognizer?.isTouched == true
    }

    /// Scrolls to the end in the next layout pass if the reader has not left it.
    ///
    /// Every view does so, because a table view can hide the cell of the changed document before
    /// the content grows, and a view in a hidden cell may never take the height of its document.
    /// The content can also grow under a finger, and no later change has to come after the finger
    /// lifts.
    private func returnToEnd() {
        guard followsEnd else {
            return
        }
        returnToEndTime = CACurrentMediaTime()
        returnToPlace()
    }

    /// Makes the views scroll to the reader's place in their next layout pass.
    private func returnToPlace() {
        for view in views.allObjects {
            view.returnToScrollAnchor()
        }
    }

    /// Returns whether a collection view is at the end of its content and the place of a reader who does not
    /// follow the end is below.
    ///
    /// That is the case while the row of a document near the end lacks the height that the document has at a
    /// new width. UIKit's own layouts move the offset as the row takes that height, but a layout of the app
    /// can leave the offset alone.
    func isPlaceBelowEnd(of scrollView: UIScrollView) -> Bool {
        scrollView is UICollectionView && !followsEnd && !takesNextChange
            && offset > scrollView.contentOffset.y + 1
            && scrollView.contentOffset.y >= Self.end(of: scrollView, growth: 0) - 1
    }

    /// Returns whether a list or a table view has another width than the one the place belongs to.
    ///
    /// That is the case from a new width until ``takeNewWidth(of:)``. Meanwhile UIKit moves the
    /// offset back and forth as the rows take the width, so no move counts as a scroll.
    func isAtOtherWidth(than scrollView: UIScrollView) -> Bool {
        scrollView.isListOrTable && width.map { $0 != scrollView.bounds.width } ?? false
    }

    /// Returns whether a list or a table view takes a new width, from the moment it has that width until the turn
    /// is over.
    func takesWidth(of scrollView: UIScrollView) -> Bool {
        isInTurn || isAtOtherWidth(than: scrollView)
    }

    /// Moves the place with the document that it was in or above, after a list or a table view took
    /// a new width and moved its rows.
    ///
    /// The document is the first one that the reader saw, and it stays at its distance from the
    /// place. Its view scrolls there even if the document keeps its width, as one at its largest
    /// width does. If the place already moves with a document since an earlier new width, it stays
    /// with that one, although another row can reach the top of the screen at this width.
    ///
    /// If a row without a Markdown view comes first, the place is in that row. Without a document or such
    /// a row, the place becomes the offset that UIKit chose. A reader who followed the end still does, and
    /// so does one who was there before any document changed. For them, any view scrolls to the end if the
    /// list has hidden every document, because all rows end above the visible area at their new heights.
    /// Under a finger, the list stays where UIKit put it.
    ///
    /// A new width can also take a reader above the end of a table view to its end, because the
    /// content gets shorter. At the next width, that reader is one at the end.
    func takeNewWidth(of scrollView: UIScrollView) {
        if width.map({ $0 != scrollView.bounds.width }) ?? false {
            startTurn(of: scrollView)
        } else if isAboveEndBeforeNewWidth {
            take(from: scrollView)
        }
        guard isAtOtherWidth(than: scrollView) else {
            noteSize(of: scrollView)
            noteWhetherAtEnd(of: scrollView)
            findPlaceInChangedRows(of: scrollView)
            _ = returnToPlaceInRow(of: scrollView)
            return
        }
        leaveEndAboveNewRows(in: scrollView)
        lookForPlaceInRow(of: scrollView)
        findPlaceInChangedRows(of: scrollView)
        bottomInsetAtEarlierWidth = bottomInset
        let earlierBarHeight = barHeightAtWidth
        barHeightAtEarlierWidth = earlierBarHeight
        let earlierOffset =
            scrollView.contentOffset.y
            + scrollView.layer.startOfNewMoves(of: "bounds.origin", \.cgPointValue.y)
        let earlierDistance = offset - distanceMovedAtOtherWidth - earlierOffset
        distanceAtEarlierWidth = (takesNextChange ? 0 : earlierDistance) + earlierBarHeight
        distanceMovedAtOtherWidth = 0
        if let wasAtEnd, takesNextChange || wasAtEnd && scrollView is UITableView {
            followsEnd = wasAtEnd
            takesNextChange = false
        }
        followedEndAtEarlierWidth = followsEnd
        let distances = views.allObjects.compactMap { view in
            view.distanceOfText(belowAnchor: 0)
                .map { (view: view, distance: $0) }
        }
        let known = distances.first { $0.view === viewWithText && isTextFromNewWidth }
        let nearest = known ?? distances.min { $0.distance < $1.distance }
        viewAtEarlierWidth = nearest?.view
        if returnToPlaceInRow(of: scrollView) {
            viewAtEarlierWidth = nil
            takesNextChange = false
        } else if let nearest {
            offset =
                nearest.view.offsetOfScrollAnchor(in: scrollView) - Self.barHeight(of: scrollView)
            viewWithText =
                returnsToEnd(of: scrollView, hasSelection: false) ? nil : nearest.view
            nearest.view.layout?.isAnchorFromNewWidth = scrollView.isListOrTable
            rowCount = Self.rowCount(of: scrollView)
            followedRow = nil
            nearest.view.returnToScrollAnchor()
        } else if followsEnd {
            offset = scrollView.contentOffset.y
            returnToEnd()
        } else {
            take(from: scrollView)
        }
        noteSize(of: scrollView)
        widthOfEstimate = nil
        placeOfFinger = nil
        if scrollView.isTracking {
            _ = distanceDragged(in: scrollView)
        }
        hasLookedForPlaceInRow = false
        anchorBeforeMove = nil
        observedOffset = scrollView.contentOffset.y
        isSettlingAtNewWidth = true
        Task { [weak self] in
            self?.isSettlingAtNewWidth = false
            self?.distanceMovedToEarlyEnd = 0
        }
    }

    /// Notes which part of a row a reader above the end sees first if it is not in a document, once the
    /// collection view or the table view has a new width and its rows still have their earlier heights.
    ///
    /// UIKit keeps the points above the visible area instead, which hold more of the text at a larger
    /// width (iOS 26.5 and 27.2 simulators, 2026-12-28). A long message in a view of the app would move by
    /// up to a screen. The place does not know the content of that view, so it takes the part of the
    /// height. If the text of a document starts higher on the screen, that text is the place. So is a text at the
    /// top of the visible area in a cell beside that view.
    ///
    /// A row can also hold views of the app between its documents. The documents above and below the place
    /// then tell where the space of such a view begins and ends, also if the screen shows none of them.
    ///
    /// If nothing has scrolled since an earlier turn that kept a line of text, that line is still the place. Its
    /// text can be in the first line of the document at a larger width, and the visible area then begins above
    /// the document.
    ///
    /// The scroll view tells of its new size before it moves its cells, so they still have their earlier
    /// frames at the first call. An offset can be up to a pixel above the top of the row that the app
    /// scrolled to, so a point does not count. A row can also be empty, and no part of it is above the
    /// visible area then.
    private func lookForPlaceInRow(of scrollView: UIScrollView) {
        guard isAtOtherWidth(than: scrollView), !hasLookedForPlaceInRow,
            !(scrollView is UITableView && scrollView.isScrollAnimating)
        else {
            return
        }
        hasLookedForPlaceInRow = true
        leaveEndAboveNewRows(in: scrollView)
        returnFromNewEnd()
        guard placeInRow == nil else {
            placeInRow?.earlierBarHeight = barHeightAtWidth
            return
        }
        guard !followsEnd,
            wasAtEnd != true || !takesNextChange && scrollView is UICollectionView,
            viewWithText == nil || !isTextFromNewWidth
        else {
            return
        }
        let top = (takesNextChange ? observedOffset ?? offset : offset) + barHeightAtWidth
        guard !showsLineInTurn(below: top, in: scrollView) else {
            return
        }
        let rows = scrollView.cellsOfRows
            .filter { !$0.isHidden && $0.frame.height > 0 && $0.frame.maxY > top + 1 }
            .sorted { $0.frame.minY < $1.frame.minY }
        let rowAtTop = rows.first {
            $0.frame.minY <= top && space(at: top - $0.frame.minY, in: $0) != nil
        }
        guard let row = rowAtTop ?? rows.first(where: { documents(in: $0).isEmpty }),
            let (space, documentsAbove) = space(at: top - row.frame.minY, in: row),
            let indexPath = scrollView.indexPathOfRow(in: row)
        else {
            return
        }
        let distanceOfText = views.allObjects
            .compactMap { $0.distanceOfText(below: top, in: scrollView) }
            .min()
        guard distanceOfText != 0,
            rowAtTop != nil || row.frame.minY - top < distanceOfText ?? .infinity
        else {
            return
        }
        let length = space.upperBound - space.lowerBound
        placeInRow = PlaceInRow(
            cell: row,
            indexPath: indexPath,
            rowCount: scrollView.numberOfRows,
            hasDocuments: !documents(in: row).isEmpty,
            document: documents(in: row).first?.layout,
            documentsAbove: documentsAbove,
            space: space,
            partAbove: length > 0
                ? max(0, top - row.frame.minY - space.lowerBound) / length : 0,
            distanceFromTop: max(0, row.frame.minY - top),
            earlierBarHeight: barHeightAtWidth,
            top: row.frame.minY,
            height: row.frame.height,
            offset: scrollView.contentOffset.y,
            contentHeight: scrollView.heightOfNextContent
        )
        startTurn(of: scrollView)
    }

    /// Returns the Markdown views in a cell that the app does not hide, from the top down.
    private func documents(in cell: UIView) -> [MarkdownSurfaceView] {
        views.allObjects.filter { $0.enclosingCell === cell && !$0.isInHiddenView }
            .map { (view: $0, top: $0.convert(CGPoint.zero, to: cell).y) }
            .sorted { $0.top < $1.top }
            .map(\.view)
    }

    /// Returns the space in a row that holds a place and the number of documents above it, or `nil` if a
    /// document holds the place.
    ///
    /// The space reaches from the lowest end of the documents above the place to the highest start of those
    /// below it, because documents can be side by side.
    private func space(
        at place: CGFloat,
        in row: UIView
    ) -> (range: Range<CGFloat>, documentsAbove: Int)? {
        let documents = documents(in: row)
        let heights = documents.map { $0.convert($0.bounds, to: row) }
        guard !heights.contains(where: { $0.minY <= place && place < $0.maxY }) else {
            return nil
        }
        let content = content(of: documents, in: row, withHeight: row.frame.height)
        let ends = heights.map(\.maxY).filter { $0 <= place }
        let start = ends.max() ?? content.lowerBound
        let end = heights.map(\.minY).filter { $0 > place }.min() ?? content.upperBound
        return (start..<max(start, end), ends.count)
    }

    /// Returns where the content of a row with a height begins and ends in its cell, from the documents that the
    /// cell holds.
    ///
    /// A cell with a hosting configuration centers its content until it has the height that the content needs,
    /// so the content can begin above the cell. It has moved by as much as the highest of its documents. One
    /// document alone does not tell the move, because the longer of two texts side by side can begin higher.
    private func content(
        of documents: [MarkdownSurfaceView],
        in cell: UIView,
        withHeight height: CGFloat
    ) -> Range<CGFloat> {
        let tops = documents.map { $0.convert(CGPoint.zero, to: cell).y }
        let topsBeforeMove = zip(tops, documents).map { $0 - $1.moveInCell }
        let top = (tops.min() ?? 0) - (topsBeforeMove.min() ?? 0)
        return top..<top + height
    }

    /// Returns where the space of a place is in its cell now, for a row with a height.
    ///
    /// The place moves with the content of the cell, as a line of a document does. A space at the end of the
    /// row keeps its earlier height until the cell has taken the height of its documents and of the row. If the
    /// list knows a smaller height of the row before the cell has its new content, the space moves up until it
    /// ends in the row. It stays as it was while no cell shows the row.
    private func space(
        of place: PlaceInRow,
        inRowOfHeight height: CGFloat,
        of scrollView: UIScrollView
    ) -> Range<CGFloat> {
        guard place.hasDocuments else {
            return 0..<height
        }
        guard let cell = cell(of: place, in: scrollView) else {
            return place.space
        }
        let documents = documents(in: cell)
        guard documents.count >= max(1, place.documentsAbove) else {
            return place.space
        }
        let heights = documents.map { $0.convert($0.bounds, to: cell) }
        let content = content(of: documents, in: cell, withHeight: height)
        let hasRowHeight = cell.bounds.height == height
        let isSettled = hasRowHeight && !documents.contains { $0.growthBeforeCell != 0 }
        let start = heights.prefix(place.documentsAbove).map(\.maxY).max() ?? content.lowerBound
        let length = place.space.upperBound - place.space.lowerBound
        let end = max(
            start,
            heights.dropFirst(place.documentsAbove).map(\.minY).min()
                ?? (isSettled ? content.upperBound : start + length)
        )
        let overhang = hasRowHeight ? 0 : max(0, end - content.upperBound)
        let top = max(content.lowerBound, start - overhang)
        return top..<max(top, end - overhang)
    }

    /// Returns the cell that shows the row of a place, or `nil` if UIKit has given it to another row.
    private func cell(of place: PlaceInRow, in scrollView: UIScrollView) -> UIView? {
        place.cell.flatMap { scrollView.indexPathOfRow(in: $0) == place.indexPath ? $0 : nil }
    }

    /// Returns whether a document in the row of ``placeInRow`` has still to take its exact height for the
    /// width.
    ///
    /// Without a window or in a hidden cell, a document could wait for as long as the list exists, and the turn
    /// would ask for every frame until then.
    private func awaitsDocumentsOfPlace(in scrollView: UIScrollView) -> Bool {
        guard scrollView.window != nil,
            let cell = placeInRow.flatMap({ cell(of: $0, in: scrollView) }), !cell.isHidden
        else {
            return false
        }
        return documents(in: cell).contains { $0.layout?.awaitsHeightsForWidth == true }
    }

    /// Moves the place back down to where it was before a collection view that begins to turn got taller.
    private func returnFromNewEnd() {
        guard let move = moveBeforeTurn else {
            return
        }
        moveToNewEnd = nil
        followsEnd = false
        offset += move.distance
        for view in views.allObjects {
            view.moveAnchor(by: move.distance)
        }
    }

    /// Returns the row of a place in the layout that the scroll view shows next, or `nil` until the place
    /// knows the rows that the app has added or removed.
    private func frameOfRow(of place: PlaceInRow, in scrollView: UIScrollView) -> CGRect? {
        scrollView.numberOfRows == place.rowCount
            ? scrollView.frameOfRow(at: place.indexPath) : nil
    }

    /// Returns whether the list has moved the content offset with the row of ``placeInRow`` or because rows
    /// took new heights.
    ///
    /// UIKit moves the offset by the growth of the rows above, of the row itself, or of both. A layout can
    /// move it for a row below too, by as much as the content grows. UIKit can also undo a move to the end
    /// that it made in the turn. Any other move is a scroll of the app.
    private func movedWithPlaceInRow(_ scrollView: UIScrollView) -> Bool {
        guard let placeInRow, let list = scrollView as? UICollectionView, !isTouched(list),
            !list.isDecelerating, let row = frameOfRow(of: placeInRow, in: list)
        else {
            return false
        }
        let distance = list.contentOffset.y - placeInRow.offset
        let shift = row.minY - placeInRow.top
        let growth = row.height - placeInRow.height
        let growthOfContent =
            list.heightOfNextContent - placeInRow.contentHeight
        return [shift, growth, shift + growth, growthOfContent]
            .contains { abs($0) > 0.5 && abs(distance - $0) < 1 }
            || movedBackFromEarlyEnd(by: list.contentOffset.y - (observedOffset ?? 0))
    }

    /// Finds ``placeInRow`` again if the app has added or removed rows in the turn.
    ///
    /// The row can have moved up or down with the rows above it. If it has gone, the place becomes the top
    /// of the row that follows it, so the reader sees the rows around the gap.
    ///
    /// Call this in the layout pass of a view, once the scroll view has given its cells to the rows.
    private func findPlaceInChangedRows(of scrollView: UIScrollView) {
        guard var place = placeInRow else {
            return
        }
        let growth = scrollView.numberOfRows - place.rowCount
        guard growth != 0 else {
            return
        }
        if let indexPath = indexPathOfCell(of: place, in: scrollView, growth: growth) {
            place.indexPath = indexPath
        } else if growth < 0, let indexPath = Self.firstRow(from: place.indexPath, in: scrollView) {
            place.indexPath = indexPath
            place.hasDocuments = false
            place.partAbove = 0
            place.distanceFromTop = 0
        } else {
            placeInRow = nil
            return
        }
        place.rowCount += growth
        placeInRow = place
    }

    /// Returns the index path that the cell of a place has after the app added or removed rows, or `nil` if
    /// the cell does not show the row any more.
    ///
    /// The scroll view can use the cell again for another row in the same layout pass. That row shows another
    /// document, or it is farther from the earlier index path than the rows that came or went can have moved
    /// it.
    private func indexPathOfCell(
        of place: PlaceInRow,
        in scrollView: UIScrollView,
        growth: Int
    ) -> IndexPath? {
        guard let cell = place.cell, !cell.isHidden,
            let indexPath = scrollView.indexPathOfRow(in: cell),
            indexPath.section == place.indexPath.section,
            case let documents = documents(in: cell), documents.isEmpty != place.hasDocuments,
            documents.isEmpty || documents.contains(where: { $0.layout === place.document })
        else {
            return nil
        }
        let shift = indexPath.item - place.indexPath.item
        return (min(0, growth)...max(0, growth)).contains(shift) ? indexPath : nil
    }

    /// Returns the first index path from another one on that has a row, or `nil` if no row follows.
    private static func firstRow(
        from indexPath: IndexPath,
        in scrollView: UIScrollView
    ) -> IndexPath? {
        if scrollView.hasRow(at: indexPath) {
            return indexPath
        }
        let sections = (0..<scrollView.numberOfRowSections).dropFirst(indexPath.section + 1)
        return sections.first { scrollView.rowCount(ofSection: $0) > 0 }
            .map { IndexPath(item: 0, section: $0) }
    }

    /// Scrolls to the same part of the space in a row that the reader saw at the earlier width.
    ///
    /// The rows take their new heights in several steps, so every step calls the method again. UIKit's
    /// animation of the turn then moves the text only sideways, as it does for a line of a document.
    ///
    /// - Returns: `false` if the place is not in such a space, or if the app or the reader has scrolled.
    private func returnToPlaceInRow(of scrollView: UIScrollView) -> Bool {
        takeUnobservedScroll(in: scrollView)
        guard var place = placeInRow, let row = frameOfRow(of: place, in: scrollView) else {
            return false
        }
        let barHeight = Self.barHeight(of: scrollView)
        if let cell = scrollView.cellOfRow(at: place.indexPath) {
            place.cell = cell
            place.document = documents(in: cell).first?.layout
        }
        place.space = space(of: place, inRowOfHeight: row.height, of: scrollView)
        offset =
            row.minY + place.space.lowerBound
            + place.partAbove * (place.space.upperBound - place.space.lowerBound)
            - place.distanceFromTop - barHeight
        viewWithText = nil
        isScrolling = true
        defer { isScrolling = false }
        endReturnOfUIKit(in: scrollView)
        let target = target(in: scrollView, shift: 0, growth: 0, hasSelection: false)
        if abs(scrollView.contentOffset.y - target) > 0.5 {
            scrollView.contentOffset.y = target
        }
        observedOffset = scrollView.contentOffset.y
        place.top = row.minY
        place.height = row.height
        place.offset = scrollView.contentOffset.y
        place.contentHeight = scrollView.heightOfNextContent
        placeInRow = place
        if scrollView.startsWidthAnimation {
            endVerticalMoves(in: scrollView)
            scrollView.slideContent(by: barHeight - place.earlierBarHeight)
        }
        return true
    }

    /// Scrolls to a place in a row without a Markdown view after a table view has laid out its rows in a
    /// turn.
    ///
    /// A table view takes back a scroll that a view makes in its own layout pass.
    func returnToPlaceInRowOfTable(_ scrollView: UIScrollView) {
        if placeInRow != nil, keepsPlaceInTurn(of: scrollView) {
            _ = returnToPlaceInRow(of: scrollView)
        }
    }

    /// Scrolls to the place in a row that a move of the offset ended, if the list made the move because rows
    /// took new heights.
    ///
    /// A layout can move the offset before it has the new heights, so the move first looks like a scroll of
    /// the app, even to the end. The heights are there once the content has its new size.
    private func returnToPlaceInRow(
        of scrollView: UIScrollView,
        before move: AnchorBeforeMove?
    ) -> Bool {
        guard isInTurn, placeInRow == nil, let move, let place = move.placeInRow else {
            return false
        }
        placeInRow = place
        guard movedWithPlaceInRow(scrollView) else {
            placeInRow = nil
            return false
        }
        followsEnd = move.followsEnd
        takesNextChange = move.takesNextChange
        return returnToPlaceInRow(of: scrollView)
    }

    /// Starts a turn, which lasts until the documents have their heights for the new width and UIKit has
    /// finished its animation.
    private func startTurn(of scrollView: UIScrollView) {
        if !scrollView.isListOrTable {
            returnToEnd()
        }
        framesLeftInTurn = Self.mostFramesAfterTurn
        guard !isInTurn else {
            return
        }
        isInTurn = true
        rowsBeforeNewHeights = nil
        largestHeight = 0
        noteLargestHeight(of: scrollView)
        if scrollView.isListOrTable {
            watchWithoutViews(scrollView)
        }
        endTurn(of: scrollView)
    }

    /// Watches a list as long as it has no Markdown view that does.
    ///
    /// A row without one can fill the screen while the rows take a new width. The last view then leaves the
    /// list in the middle of a layout pass, and the rows go on to take their heights.
    ///
    /// The place takes the new width as soon as the content does, because the app can scroll right after
    /// that. If the app has added or removed rows, the cells do not show them yet, so the next frame does it.
    private func watchWithoutViews(_ list: UIScrollView) {
        let size = list.observe(\.contentSize, options: [.prior]) { [weak self] list, change in
            let isPrior = change.isPrior
            MainActor.assumeIsolated {
                guard let self, self.views.anyObject == nil else {
                    return
                }
                if isPrior {
                    self.takeUnobservedScroll(in: list)
                }
                self.contentSizeChanges(in: list, isPrior: isPrior)
                if !isPrior, self.placeInRow?.rowCount == list.numberOfRows {
                    self.takeNewWidth(of: list)
                }
            }
        }
        let offset = list.observe(\.contentOffset, options: [.old, .new]) {
            [weak self] list, change in
            let moves = change.oldValue?.y != change.newValue?.y
            MainActor.assumeIsolated {
                guard let self, self.views.anyObject == nil else {
                    return
                }
                self.moveToEstimateOfPlace(in: list)
                if moves {
                    self.offsetDidMove(in: list)
                }
            }
        }
        observationsInTurn = [size, offset]
    }

    /// Ends the turn once no document waits for a height, which gives the end back to the host.
    ///
    /// The turn also ends after ``mostFramesAfterTurn`` without UIKit's animation of it. If the place is in a
    /// row with documents, these frames begin once all of them have their exact heights.
    ///
    /// The views compare the heights of their rows at the same frame, and the decision comes after that.
    /// Otherwise it would wait for one more frame, and new text could move the scroll view in it.
    ///
    /// The turn holds the place until then, because the list can have no Markdown view that does. The place
    /// then takes the new width here, as it does in the layout pass of a view otherwise.
    private func endTurn(of scrollView: UIScrollView) {
        NextFrame.main.schedule { [weak scrollView] in
            Task {
                self.endTurnOrWait(in: scrollView)
            }
        }
    }

    private func endTurnOrWait(in scrollView: UIScrollView?) {
        framesLeftInTurn -= 1
        if let scrollView {
            if !observationsInTurn.isEmpty, views.anyObject == nil {
                takeNewWidth(of: scrollView)
            }
            returnToPlaceInRowOfTable(scrollView)
            if Self.heightAboveInset(of: scrollView) < largestHeight {
                returnToPlaceBelowEnd(in: scrollView)
            }
            largestHeight = 0
            noteLargestHeight(of: scrollView)
        }
        if let scrollView, scrollView.animatesWidth || awaitsDocumentsOfPlace(in: scrollView) {
            framesLeftInTurn = Self.mostFramesAfterTurn
            endTurn(of: scrollView)
        } else if let scrollView, framesLeftInTurn > 0,
            views.allObjects.contains(where: \.awaitsHeight)
        {
            endTurn(of: scrollView)
        } else {
            isInTurn = false
            observationsInTurn = []
            offsetsBeforeScrolls = []
            if let scrollView, scrollView is UITableView, !followsEnd {
                take(from: scrollView)
            } else if let scrollView, placeInRow != nil {
                placeInRow = nil
                offset = scrollView.contentOffset.y
            }
        }
    }

    /// Notes the height of the scroll view for ``largestHeight``.
    ///
    /// The app can add a row below a reader who follows the end. The views do not scroll to that row, and a
    /// smaller height does not change that.
    private func noteLargestHeight(of scrollView: UIScrollView) {
        if !followsEnd || scrollView.contentOffset.y >= Self.end(of: scrollView, growth: 0) - 1 {
            largestHeight = max(largestHeight, Self.heightAboveInset(of: scrollView))
        }
    }

    /// Scrolls down to the place in a turn if the end of the content held the scroll view above it and the
    /// scroll view has got shorter.
    ///
    /// A keyboard goes away for a moment in a turn. The scroll view is too tall then for a place near the
    /// end. It gets shorter again without a change of a document, so no view would scroll.
    private func returnToPlaceBelowEnd(in scrollView: UIScrollView) {
        let hasSelection = views.anyObject?.hasSelection(in: scrollView) ?? false
        let target = target(in: scrollView, shift: 0, growth: 0, hasSelection: hasSelection)
        if target > scrollView.contentOffset.y + 1 {
            scroll(scrollView, by: 0, hasSelection: hasSelection)
        }
    }

    /// Removes the vertical part of UIKit's new animations of the rows of a collection view and of the
    /// Markdown views in them.
    func endVerticalMoves(in list: UIScrollView) {
        for view in views.allObjects where view.window != nil {
            view.endVerticalMoves(in: list)
        }
        list.endVerticalMovesOfRows()
    }

    /// Slides the content of a collection view from the place where its end was at the bottom of the
    /// earlier visible area, if it is there after the turn too.
    ///
    /// The bottom inset can change in the turn, for example because a keyboard is lower in landscape.
    /// If all of the content fits on the screen after the turn, it ends above the bottom.
    func slideToEnd(of list: UICollectionView) {
        guard let bottomInsetAtEarlierWidth,
            abs(list.contentOffset.y - Self.end(of: list, growth: 0)) < 1
        else {
            return
        }
        let earlierHeight =
            list.bounds.height
            + list.layer.startOfNewMoves(of: "bounds.size", \.cgSizeValue.height)
        let earlierBottom = earlierHeight - bottomInsetAtEarlierWidth
        list.slideContent(by: list.contentSize.height - list.contentOffset.y - earlierBottom)
    }

    /// Keeps the last row of a table view on screen while UIKit animates it to a new width, if the
    /// reader follows the end and the table view is there.
    ///
    /// If all rows fit at the earlier width, the last row was not at the bottom, so UIKit's animation
    /// stays as it is.
    func keepEndOnScreen(in table: UITableView) {
        if followsEnd, let bottomInsetAtEarlierWidth,
            abs(table.contentOffset.y - Self.end(of: table, growth: 0)) < 1
        {
            table.animateOffsetWithLastRow(fromInset: bottomInsetAtEarlierWidth)
        }
    }

    /// Notes whether a list or a table view is at the end of its content and how large its bottom
    /// inset is, unless it is taking a new width.
    private func noteWhetherAtEnd(of scrollView: UIScrollView) {
        guard scrollView.isListOrTable, !isAtOtherWidth(than: scrollView) else {
            return
        }
        let end = Self.end(of: scrollView, growth: 0)
        let fits =
            end <= -scrollView.adjustedContentInset.top || Self.isTableViewAtTop(scrollView)
        wasAtEnd = fits ? nil : scrollView.contentOffset.y >= end - 1
        bottomInset = fits ? nil : scrollView.adjustedContentInset.bottom
        barHeightAtWidth = Self.barHeight(of: scrollView)
    }

    /// Returns whether the place moves with the text of a view.
    func movesWithText(of view: MarkdownSurfaceView) -> Bool {
        viewWithText === view
    }

    /// Returns whether a view has to take a layout pass after a scroll, although it stays off screen.
    ///
    /// The place moves to a new width and returns to its row in the layout passes of the views. If all of
    /// them stay off screen, one of them does that. A long message in a view of the app can fill the
    /// screen, for example.
    func needsLayoutPass(of view: MarkdownSurfaceView) -> Bool {
        let views = views.allObjects.filter { !$0.isResting }
        return views.first === view && views.allSatisfy(\.staysOffScreen)
    }

    /// Moves the anchors of the views that rest in hidden cells with the scroll view, or makes the views
    /// watch it again if it has another size than the one the place belongs to.
    ///
    /// A list can show such a cell in the middle of its layout for a new width. The view would then
    /// take its layout pass at once, and the place would take the width before UIKit has made all of
    /// its moves of the offset for it. UIKit sets the offset for the new size before that layout, even
    /// if it stays the same. A view that asks for its layout pass at that time takes it after the
    /// moves.
    ///
    /// Every view that watches the scroll view calls this for the same move, and only the first call
    /// looks at the others. A move that UIKit makes while the content changes its size is not one of the
    /// reader, so the anchors take it only with the next move.
    func updateRestingViews(in scrollView: UIScrollView) {
        let hasOtherSize =
            width.map { $0 != scrollView.bounds.width || height != scrollView.bounds.height }
            ?? false
        guard hasOtherSize || !isResizing && boundsOfRestingViews != scrollView.bounds else {
            return
        }
        boundsOfRestingViews = scrollView.bounds
        for view in views.allObjects where view.isResting {
            if hasOtherSize {
                view.endRest()
                view.takeOffset()
            } else {
                view.followScrollAtRest()
            }
        }
    }

    /// Returns whether a view other than this one watches the scroll view.
    func isWatched(byOtherThan view: MarkdownSurfaceView) -> Bool {
        views.allObjects.contains { $0 !== view && !$0.isResting }
    }

    /// Returns whether the place moves with the text of another view than this one.
    ///
    /// This view can then show another document without an effect on the reader, as it does when its
    /// cell comes back on screen for another row.
    func movesWithTextOfOtherView(than view: MarkdownSurfaceView) -> Bool {
        viewWithText.map { $0 !== view && $0.ownsAnchor } ?? false
    }

    /// Makes the place move with the first text that the reader sees, unless the next scroll of the views goes
    /// to the end.
    ///
    /// Call this before a document changes its height a lot. The collection view then moves the
    /// offset too, so an offset alone would not tell the text at the place.
    func startMovingWithVisibleText(in scrollView: UIScrollView) {
        if !returnsToEnd(of: scrollView, hasSelection: false), viewWithText == nil,
            let view = firstViewWithVisibleText(in: scrollView)
        {
            startMovingWithText(of: view, in: scrollView)
        }
    }

    private func startMovingWithText(of view: MarkdownSurfaceView, in scrollView: UIScrollView) {
        viewWithText = view
        rowCount = Self.rowCount(of: scrollView)
        followedRow = nil
        let change = Self.changeOfRow(
            with: view,
            in: scrollView,
            since: notedRows(in: scrollView)
        )
        view.setAnchor(toOffset: offsetBeforeGrowth, in: scrollView, change: change)
    }

    /// Makes the place an offset again if it moved with the text of a view.
    func stopMovingWithText(of view: MarkdownSurfaceView) {
        if viewWithText === view {
            viewWithText = nil
        }
    }

    /// Notes where the Markdown views of a cell are before one of them grows, unless the cell has
    /// still to take a growth.
    func noteAnchorsBeforeGrowth(in cell: UIView) {
        guard !hasGrowth(in: cell) else {
            return
        }
        for view in views.allObjects where view.enclosingCell === cell {
            view.noteAnchorBeforeGrowth(in: cell)
        }
    }

    /// Returns whether a Markdown view in a cell has a new height that the cell has not taken yet.
    func hasGrowth(in cell: UIView) -> Bool {
        views.allObjects.contains { $0.growthBeforeCell != 0 && $0.enclosingCell === cell }
    }

    /// Whether a Markdown view has grown and its row has not taken the new height yet.
    private var hasGrowthBeforeRow: Bool {
        views.allObjects.contains { $0.growthBeforeCell != 0 && !$0.isInCellWithoutRow }
    }

    /// Returns whether a row on screen has another height in the layout than before.
    private func hasChangedRows(in scrollView: UIScrollView) -> Bool {
        (scrollView as? UICollectionView).map { !changedRows(in: $0).isEmpty } ?? false
    }

    /// Returns whether the app has just added or removed rows and UIKit sets up their animation.
    ///
    /// An app can also scroll in an animation, for example to keep the text in place while a row opens.
    /// The number of rows then stays the same, and no row goes away.
    private func isAnimatingChangedRows(in scrollView: UIScrollView) -> Bool {
        guard UIView.inheritedAnimationDuration > 0, let list = scrollView as? UICollectionView,
            let earlierRowCount
        else {
            return false
        }
        return Self.rowCount(of: list) != earlierRowCount || Self.hasJustRemovedRow(from: list)
    }

    /// Returns whether the app has removed a row from a collection view in the same work.
    ///
    /// The number of rows does not tell that if another row takes its place. UIKit shows the cell of the
    /// removed row without an index path until its animation ends. The animation has no start time until
    /// Core Animation commits it, so one from earlier work has a time (iOS 26.5 and 27.2 simulators,
    /// 2026-12-30).
    private static func hasJustRemovedRow(from list: UICollectionView) -> Bool {
        list.subviews.contains {
            guard let cell = $0 as? UICollectionViewCell, !cell.isHidden,
                list.indexPath(for: cell) == nil
            else {
                return false
            }
            let animations = (cell.layer.animationKeys() ?? []).compactMap(cell.layer.animation)
            return animations.contains { $0.beginTime == 0 }
        }
    }

    /// Returns the points that the Markdown views above a view in the same cell have grown and the
    /// cell has not.
    func growth(above view: MarkdownSurfaceView, in cell: UIView) -> CGFloat {
        let top = view.convert(CGPoint.zero, to: cell).y
        return views.allObjects.reduce(0) { growth, other in
            guard other !== view, other.enclosingCell === cell,
                other.convert(CGPoint.zero, to: cell).y < top
            else {
                return growth
            }
            return growth + other.growthBeforeCell
        }
    }

    /// Makes the place an offset again if its view no longer tells where the text is.
    ///
    /// Another view that shows the same document can have set the anchor since. After the views followed
    /// a row off the screen, its cell can also show another row. UIKit gives the cell away in the same
    /// layout pass, and hosted content still shows the document of the earlier row then (iOS 26.5 and
    /// 27.2 simulators, 2026-12-29). If the place followed the view to the other row, UIKit would give the
    /// cell back to the earlier one, and the pass would never end. If the cell has another index path in a
    /// later pass, the app has moved the row, and the place moves with it.
    private func stopMovingWithTextOfOtherView(in scrollView: UIScrollView) {
        if let viewWithText,
            !viewWithText.ownsAnchor || hasLeftFollowedRow(viewWithText, in: scrollView)
        {
            self.viewWithText = nil
        }
    }

    /// Returns whether the views followed the row of a view off the screen and its cell shows another row
    /// now.
    private func hasLeftFollowedRow(
        _ view: MarkdownSurfaceView,
        in scrollView: UIScrollView
    ) -> Bool {
        guard let followedRow, let list = scrollView as? UICollectionView,
            let cell = view.enclosingCell as? UICollectionViewCell,
            let row = list.indexPath(for: cell)
        else {
            return false
        }
        return row != followedRow
    }

    /// Moves the place to where the text is after the view moved in its row, if the place moves
    /// with the text of the view.
    ///
    /// A cell with a hosting configuration centers the view until it takes the height of the view, and
    /// some cells never take it. The place therefore follows the text where it is now, not where it
    /// should end up.
    func moveWithText(of view: MarkdownSurfaceView, in scrollView: UIScrollView) {
        stopMovingWithTextOfOtherView(in: scrollView)
        guard viewWithText === view, !view.isInCellWithoutRow else {
            return
        }
        let newOffset = offset(ofTextIn: view, in: scrollView)
        guard abs(newOffset - offset) > 0.5 else {
            return
        }
        offset = newOffset
        view.returnToScrollAnchor()
    }

    /// Takes the place from the scroll view after the reader or the app scrolled it.
    ///
    /// A move that UIKit makes while the content size changes, while a collection view takes a new
    /// width or because a row takes a new height does not count, and neither does a scroll by a
    /// Markdown view.
    ///
    /// UIKit also moves the offset for the safe area before the scroll view has a size. Nothing is on screen
    /// then, so nobody has scrolled.
    ///
    /// A move that puts the first visible row of a table view out of place can be the app's, but
    /// UIKit also makes one for a row above that gets shorter, before it moves the rows (iOS 26.5
    /// and 27.2 simulators, 2026-12-25). So the place notes the offset, and ``layoutRows(of:)``
    /// decides. An app that puts the offset back to where it was before the views scrolled puts the
    /// row back too, so the offset tells it here.
    func offsetDidMove(in scrollView: UIScrollView) {
        if isScrolling, isInTurn || isAtOtherWidth(than: scrollView), scrollView is UITableView,
            let observedOffset, scrollView.contentOffset.y != observedOffset
        {
            offsetsBeforeScrolls.insert(observedOffset)
        }
        defer {
            if isAtOtherWidth(than: scrollView), !isScrolling, let observedOffset {
                noteMoveInPass(of: scrollView, from: observedOffset)
            }
            noteStartOfAnimation(of: scrollView, at: observedOffset ?? scrollView.contentOffset.y)
            observedOffset = scrollView.contentOffset.y
            noteWhetherAtEnd(of: scrollView)
            watchAnimatedScroll(of: scrollView)
        }
        if isWaitingForHeights, !isScrolling {
            offset = scrollView.contentOffset.y
        }
        let hasContentChangedInReturn = returnOfUIKit?.hasContentChanged == true
        returnOfUIKit?.hasContentChanged = false
        noteLargestHeight(of: scrollView)
        lookForPlaceInRow(of: scrollView)
        noteMoveToEarlyEnd(in: scrollView)
        guard !scrollView.bounds.isEmpty, !isResizing, !isScrolling,
            !isAtOtherWidth(than: scrollView), !movedInTurnOfStack(scrollView),
            !takeScrollInTurn(of: scrollView),
            !movedWithNewHeight(of: scrollView), !movedWithPlaceInRow(scrollView),
            !movedWithRowHeights(scrollView), !movedForNewRows(scrollView),
            !movedWithEstimates(scrollView), !movedAfterReload(scrollView),
            !undidMove(scrollView, isReported: true)
        else {
            return
        }
        if scrollView.contentOffset.y == offsetBeforeMove {
            pendingLayout = nil
        }
        let isStepOfReturn = isNewReturnOfUIKit == true
        noteAnimation(of: scrollView)
        if isStepOfReturn, scrollView.isScrollAnimating {
            isNewReturnOfUIKit = false
        }
        if hasContentChangedInReturn,
            abs(scrollView.contentOffset.y - Self.end(of: scrollView, growth: 0)) < 1
        {
            endReturnOfUIKit(in: scrollView)
        }
        let earlier = anchorBeforeMove(in: scrollView)
        guard
            !(followsEnd || takesNextChange) || !isPastEnd(of: scrollView)
                || isScrollToNewRow(scrollView)
        else {
            offset = scrollView.contentOffset.y
            anchorBeforeMove = scrollView.isScrollAnimating ? nil : earlier
            return
        }
        let wasAboveEnd = (observedOffset ?? 0) < Self.end(of: scrollView, growth: 0) - 1
        let move = moveToNewEnd(of: scrollView)
        take(from: scrollView)
        moveToNewEnd = move
        if scrollView is UICollectionView, followsEnd, wasAboveEnd, !isTouched(scrollView),
            !scrollView.isDecelerating
        {
            waitForEndOfScroll()
        }
        endAnimationOfUIKit(in: scrollView)
        if !followsEnd, let table = scrollView as? UITableView, !isFirstRowInPlace(in: table) {
            pendingLayout?.offsetWithRowOutOfPlace = offset
        }
        anchorBeforeMove = earlier
        if followsEnd, isAboveEndAfterTouch, scrollView.isDecelerating {
            isAboveEndAfterTouch = false
            lastEnd = offset
            returnToEnd()
        }
    }

    /// The width of a table view for which the place has moved to the estimate of its line.
    private var widthOfEstimate: CGFloat?

    /// Moves a table view that takes a new width to where the reader's place will be by an estimate, before
    /// the table view lays out its rows.
    ///
    /// The row can get so much shorter that all of it ends above the screen. The table view would then give
    /// its cell away. A row that gets longer stays on the screen without the estimate, which can also lie
    /// below the end of the content while the rows still have their earlier heights.
    ///
    /// The estimate is never above the row. A cell centers a document that has grown before the row has, so
    /// the document can start above it. At an offset there, the table view would keep another row in place.
    func moveToEstimateOfPlace(in scrollView: UIScrollView) {
        guard let table = scrollView as? UITableView, isAtOtherWidth(than: table), !followsEnd,
            wasAtEnd != true, !table.isScrollAnimating, widthOfEstimate != table.bounds.width,
            let width
        else {
            return
        }
        widthOfEstimate = table.bounds.width
        lookForPlaceInRow(of: table)
        let estimate: CGFloat
        if let placeInRow {
            let place = table.contentOffset.y + barHeightAtWidth
            let distance = max(0, place - placeInRow.top) * width / table.bounds.width
            estimate = min(place, placeInRow.top + distance) - barHeightAtWidth
        } else {
            let nearest = views.allObjects
                .compactMap { view in
                    view.distanceOfText(belowAnchor: 0).map { (view, $0) }
                }
                .min { $0.1 < $1.1 }
            guard let (view, _) = nearest, let layout = view.layout, let cell = view.enclosingCell
            else {
                return
            }
            let newWidth = view.bounds.width + table.bounds.width - width
            let place = layout.anchor
            guard newWidth > 0, place > 0 else {
                return
            }
            let top = max(0, view.convert(CGPoint.zero, to: cell).y) + cell.frame.minY
            estimate = top + place * view.bounds.width / newWidth - barHeightAtWidth
        }
        guard estimate < table.contentOffset.y else {
            return
        }
        isScrolling = true
        defer { isScrolling = false }
        table.contentOffset.y = estimate
    }

    /// Returns whether a table view has moved its offset for new heights of its rows in a turn, and lets the
    /// view with the line at the reader's place scroll back then.
    private func movedInTurnOfTable(_ scrollView: UIScrollView) -> Bool {
        guard keepsPlaceInTurn(of: scrollView), !scrollView.isDecelerating else {
            return false
        }
        viewWithText?.returnToScrollAnchor()
        if placeInRow != nil {
            for view in views.allObjects {
                view.setNeedsLayout()
            }
        }
        return true
    }

    /// The points by which the content grew when it last took another height.
    private var latestGrowthInTurn: CGFloat = 0

    /// Takes the place from a table view in a turn if the app or the reader has scrolled.
    ///
    /// The table view takes back a scroll of the views in its own layout pass and does not report that. It
    /// does report a move for rows above the screen that have taken their exact heights, by as much as the
    /// content has grown. It can also report the move for a bar that gets another height only after the
    /// rows are at their new places. The place already counts both, so the views undo such a move at once.
    /// In a later layout pass, the table view would already have given the cell at the place to another
    /// row.
    ///
    /// A finger can stay on the table view through the turn. Then the place moves with it, and any move by
    /// another distance is UIKit's. Without a finger, any other move is a scroll.
    ///
    /// - Returns: `false` if the views do not keep the place in a turn of a table view.
    private func takeScrollInTurn(of scrollView: UIScrollView) -> Bool {
        guard isInTurn, scrollView is UITableView, !followsEnd,
            viewWithText != nil || placeInRow != nil
        else {
            return false
        }
        let earlierOffset = observedOffset ?? offset
        let distance = scrollView.contentOffset.y - earlierOffset
        guard distance != 0 else {
            return true
        }
        let shrinkageOfBar = barHeightAtEarlierWidth - Self.barHeight(of: scrollView)
        let isMoveOfUIKit =
            abs(distance - latestGrowthInTurn) < 1 || abs(distance - shrinkageOfBar) < 1
        if !scrollView.isTracking {
            placeOfFinger = nil
        }
        let dragged = scrollView.isTracking ? distanceDragged(in: scrollView) : 0
        guard isMoveOfUIKit || scrollView.isTracking, movedInTurnOfTable(scrollView) else {
            take(from: scrollView)
            return true
        }
        if dragged != 0 {
            offset += dragged
            viewWithText?.moveAnchor(by: dragged)
            placeInRow?.distanceFromTop -= dragged
        }
        latestGrowthInTurn = 0
        if abs(distance - shrinkageOfBar) < 1 {
            barHeightAtEarlierWidth = Self.barHeight(of: scrollView)
        }
        isScrolling = true
        defer { isScrolling = false }
        scrollView.contentOffset.y = earlierOffset + dragged
        return true
    }

    /// The place of the finger in the table view when the views last asked for the distance that it moved.
    private var placeOfFinger: CGFloat?

    /// Returns the points by which the finger has moved the content up since the last call in the turn.
    private func distanceDragged(in scrollView: UIScrollView) -> CGFloat {
        let place = scrollView.panGestureRecognizer.translation(in: scrollView.superview).y
        defer { placeOfFinger = place }
        return placeOfFinger.map { $0 - place } ?? 0
    }

    /// Whether a table view takes a new width and the views keep the place of a reader above the end
    /// meanwhile.
    ///
    /// The table view has its offset for itself again after the turn, and as soon as the app scrolls with an
    /// animation. A scroll of the views would end that animation.
    func keepsPlaceInTurn(of scrollView: UIScrollView) -> Bool {
        isInTurn && scrollView is UITableView && !followsEnd && !scrollView.isScrollAnimating
            && (viewWithText != nil || placeInRow != nil)
    }

    /// Returns whether the place stays with the text of a document that gets more text.
    ///
    /// At any other time, it becomes an offset when a streaming document grows. In the layout pass in which a list
    /// takes a new width, that offset can hold the new height of a row above twice. The position of the text already
    /// counts it, and the view in that row scrolls by it as well. The text corrects that in its own layout pass.
    func staysWithGrowingText(in scrollView: UIScrollView) -> Bool {
        isSettlingAtNewWidth || keepsPlaceInTurn(of: scrollView)
    }

    /// Returns whether the offset of a scroll view with a stack has moved because the phone turns, and not
    /// because the reader or the app has scrolled.
    ///
    /// SwiftUI gives the content its new width first. Then it changes the insets, and UIKit moves the
    /// offset by the change of the top inset. A `LazyVStack` also moves the offset by itself, because it
    /// estimates its rows again. A reader who follows the end leaves it by none of these moves.
    ///
    /// The content can also get another width without a turn, as a text grows. A drag then counts at once.
    /// After any other move, the next layout pass finds the scroll view at its earlier width, and
    /// ``takeNewWidth(of:)`` takes the place from it.
    ///
    /// When the phone turns back, the scroll view gets taller before the documents do. UIKit then moves the
    /// offset up to the end that the content has at that moment (iOS 26.5 and 27.2 simulators,
    /// 2026-12-30). A reader just above the end is not at the end by that, so the place stays where it was
    /// until the documents have their heights.
    ///
    /// Every view reports each move. After the first report the offset has not moved any more, so the
    /// other reports change nothing.
    private func movedInTurnOfStack(_ scrollView: UIScrollView) -> Bool {
        guard !scrollView.isListOrTable, let width, let observedOffset else {
            return false
        }
        let isMovedByReader = isTouched(scrollView) || scrollView.isDecelerating
        guard
            width != scrollView.bounds.width
                || contentWidth != scrollView.contentSize.width && !isMovedByReader
        else {
            return false
        }
        let end = Self.end(of: scrollView, growth: 0)
        isAboveEndBeforeNewWidth = followsEnd && scrollView.contentOffset.y < end - 1
        let isMoveToEnd = observedOffset > end && abs(scrollView.contentOffset.y - end) < 0.5
        return followsEnd || scrollView.contentOffset.y == observedOffset || isMoveToEnd
    }

    /// Returns whether UIKit has moved the offset for a new height of a collection view in a turn, and
    /// returns to the place then.
    ///
    /// If the layout asks for another pass at a new size, UIKit moves the offset by half of the change, so
    /// the middle of the visible area stays, and rounds it to whole points. If the list gets taller at its
    /// end or gets a smaller bottom inset there, UIKit first moves the offset to the new end (iOS 26.5 and
    /// 27.2 simulators, 2026-12-29). A keyboard that goes away in a turn changes the height in every
    /// frame, also after the new width. A reader would lose the first line then, and a reader at the end
    /// would leave it.
    private func movedWithNewHeight(of scrollView: UIScrollView) -> Bool {
        let growth = scrollView.bounds.height - height
        let isTaller = Self.heightAboveInset(of: scrollView) > heightAboveInset
        guard isInTurn, growth != 0 || isTaller, !takesNextChange, let observedOffset,
            scrollView is UICollectionView, !isTouched(scrollView), !scrollView.isDecelerating
        else {
            return false
        }
        let end = Self.end(of: scrollView, growth: 0)
        let distance = scrollView.contentOffset.y - min(observedOffset, end)
        let isMoveToNewEnd = movedToNewEnd(scrollView)
        guard isMoveToNewEnd || distance * growth < 0 && abs(distance + growth / 2) < 1 else {
            return false
        }
        if !isMoveToNewEnd {
            height = scrollView.bounds.height
        }
        for view in views.allObjects {
            view.returnToScrollAnchor()
        }
        return true
    }

    /// Returns whether UIKit has moved the offset up to the new end of a collection view that got taller.
    private func movedToNewEnd(_ scrollView: UIScrollView) -> Bool {
        guard scrollView is UICollectionView, let observedOffset,
            Self.heightAboveInset(of: scrollView) > heightAboveInset
        else {
            return false
        }
        let end = Self.end(of: scrollView, growth: 0)
        return observedOffset > end && abs(scrollView.contentOffset.y - end) < 0.5
    }

    /// Returns the move of a reader above the end to a new end, or `nil` if UIKit made no such move.
    ///
    /// A collection view can get taller in several steps, so the distance and the time count from the first
    /// one.
    private func moveToNewEnd(of scrollView: UIScrollView) -> MoveToNewEnd? {
        guard !takesNextChange, !followsEnd || moveBeforeTurn != nil, !isTouched(scrollView),
            !scrollView.isDecelerating, movedToNewEnd(scrollView)
        else {
            return nil
        }
        return MoveToNewEnd(
            distance: (moveBeforeTurn?.distance ?? 0) + offset - scrollView.contentOffset.y,
            time: moveBeforeTurn?.time ?? CACurrentMediaTime()
        )
    }

    /// Notes the size of the scroll view that the place belongs to.
    ///
    /// UIKit has finished its moves for a new size once a view lays out.
    private func noteSize(of scrollView: UIScrollView) {
        width = scrollView.bounds.width
        height = scrollView.bounds.height
        heightAboveInset = Self.heightAboveInset(of: scrollView)
        contentWidth = scrollView.contentSize.width
        isAboveEndBeforeNewWidth = false
    }

    private static func heightAboveInset(of scrollView: UIScrollView) -> CGFloat {
        scrollView.bounds.height - scrollView.adjustedContentInset.bottom
    }

    /// Returns whether a collection view or a table view that the reader does not hold has its offset
    /// past the end of the content.
    ///
    /// Rows that take new heights leave the offset there in two cases. UIKit moves the offset
    /// before it changes the size of the content, and it scrolls back to the end with an animation
    /// after a row on screen got shorter. A reader who followed the end makes neither move.
    ///
    /// UIKit rounds every offset to a pixel, so an offset that is at most half a pixel past the end is at the
    /// end. The method allows a thousandth of a pixel more for the rounding error of the comparison.
    private func isPastEnd(of scrollView: UIScrollView) -> Bool {
        let scale = max(1, scrollView.traitCollection.displayScale)
        return scrollView.isListOrTable
            && !scrollView.isTracking && !scrollView.isDecelerating
            && !Self.isTableViewAtTop(scrollView)
            && (scrollView.contentOffset.y - Self.end(of: scrollView, growth: 0)) * scale > 0.501
    }

    /// Returns whether the app has scrolled a collection view to a row that its content does not include
    /// yet.
    ///
    /// UIKit goes past the old end by itself only as far as the new end of the layout, or by the growth of
    /// rows above the reader, which keeps the rows on screen in place. Any other scroll is the app's.
    private func isScrollToNewRow(_ scrollView: UIScrollView) -> Bool {
        guard let list = scrollView as? UICollectionView, let observedOffset else {
            return false
        }
        let growth = Self.growthOfLayout(of: list)
        return growth >= 1 && list.contentOffset.y < Self.end(of: list, growth: growth) - 1
            && !Self.keepsRowInPlace(in: list, from: observedOffset)
    }

    /// Returns whether a collection view has moved from an offset so that a row on screen stays in place.
    ///
    /// The layout has the new frames of the rows already, and the cells still have the earlier ones. The row
    /// at the top can grow itself, and then only its lower edge stays in place.
    private static func keepsRowInPlace(in list: UICollectionView, from offset: CGFloat) -> Bool {
        let distance = list.contentOffset.y - offset
        return list.subviews.lazy.compactMap { $0 as? UICollectionViewCell }.contains { cell in
            guard !cell.isHidden, let indexPath = list.indexPath(for: cell),
                let frame = list.collectionViewLayout.layoutAttributesForItem(at: indexPath)?.frame
            else {
                return false
            }
            return abs(frame.minY - cell.frame.minY - distance) < 1
                || abs(frame.maxY - cell.frame.maxY - distance) < 1
        }
    }

    /// Returns by how much the layout of a collection view is taller than its content, which takes its new
    /// size later.
    private static func growthOfLayout(of list: UICollectionView) -> CGFloat {
        list.collectionViewLayout.collectionViewContentSize.height - list.contentSize.height
    }

    /// Returns whether a scroll view shows its whole content and rests at its top, which is its end
    /// too then.
    private static func showsWholeContent(_ scrollView: UIScrollView) -> Bool {
        isAtTop(scrollView) && fitsOnScreen(scrollView)
    }

    /// Returns whether a scroll view is tall enough for all of its content.
    private static func fitsOnScreen(_ scrollView: UIScrollView) -> Bool {
        end(of: scrollView, growth: 0) <= 1 - scrollView.adjustedContentInset.top
    }

    /// Moves the place of a reader at the top of a stack to the new top, if UIKit has changed the inset there with
    /// the size of the content.
    ///
    /// UIKit gives the scroll view an inset for a bar only while the content does not fit on the screen. When the
    /// phone turns back to portrait, the content has its height for landscape at first, and can fit with it. As
    /// the documents take their heights, the inset comes back and UIKit moves the offset by it (iOS 26.5 and 27.2
    /// simulators, 2027-01-01). The earlier offset would then put the first line under the bar.
    ///
    /// UIKit also moves the scroll view to its top while the content is too short for a moment. The place of a
    /// reader below the top stays as it is then.
    private func takeNewTop(of scrollView: UIScrollView) {
        if offset <= topBeforeResize + 1, Self.isAtTop(scrollView), !scrollView.isListOrTable {
            offset = scrollView.contentOffset.y
        }
    }

    /// Lets a reader at the top wait for a later document if the content gets too tall for the screen before one of
    /// the documents there has grown.
    ///
    /// The other content can be a picture, but also a long message of a chat in a stack, whose reader expects to
    /// follow the answer.
    ///
    /// A new row is the exception, whatever it shows. A chat that starts short goes on to follow its texts that
    /// way, as a longer one does whose reader is at the end.
    private func waitForLaterDocument(in scrollView: UIScrollView) {
        let hasNewRows = scrollView.numberOfRows > rowsAtEnd?.count ?? 0
        if wait != nil, !hasNewRows, !Self.fitsOnScreen(scrollView) {
            followsEnd = false
            wait?.endsOnlyWithLaterDocument = true
        }
    }

    /// Returns whether a scroll view is at the top of its content.
    private static func isAtTop(_ scrollView: UIScrollView) -> Bool {
        scrollView.contentOffset.y <= 1 - scrollView.adjustedContentInset.top
    }

    /// Returns whether a scroll view is a table view at its top.
    ///
    /// Such a table view does not count as being at its end, because its estimated rows can be too
    /// short to fill it when it opens.
    private static func isTableViewAtTop(_ scrollView: UIScrollView) -> Bool {
        scrollView is UITableView && isAtTop(scrollView)
    }

    /// Notes whether UIKit itself started the animation that scrolls the scroll view.
    ///
    /// In a table view, UIKit starts its own animations only while the content changes its size, so
    /// any other one is the app's (iOS 26.5 and 27.2 simulators, 2026-12-25).
    ///
    /// In any other scroll view, UIKit's return to the end or to the top is the animation that begins outside
    /// the content, or one that has been past the end. An app's scroll from the end to an earlier message
    /// gets past the end only if a row gets shorter meanwhile. Otherwise the views leave it alone. A move
    /// that UIKit makes before the content grows can look as if the offset were past the end, so it must not
    /// count here.
    private func noteAnimation(of scrollView: UIScrollView) {
        noteStartOfAnimation(of: scrollView, at: scrollView.contentOffset.y)
        guard scrollView.isScrollAnimating else {
            isAnimationOfUIKit = nil
            returnOfUIKit = nil
            return
        }
        if scrollView is UITableView {
            isAnimationOfUIKit = isAnimationOfUIKit ?? isResizing
        } else if isNewReturnOfUIKit == true
            || scrollView.contentOffset.y > Self.end(of: scrollView, growth: 0) + 1
        {
            isAnimationOfUIKit = isAnimationOfUIKit ?? true
        }
    }

    /// Notes whether an animation that the views have not seen yet began at an offset outside the content.
    private func noteStartOfAnimation(of scrollView: UIScrollView, at offset: CGFloat) {
        guard scrollView.isScrollAnimating else {
            isNewReturnOfUIKit = nil
            return
        }
        isNewReturnOfUIKit =
            isNewReturnOfUIKit ?? Self.isOutsideContent(of: scrollView, at: offset)
    }

    /// Returns whether an offset is more than a point past the end of the content or above its top.
    private static func isOutsideContent(of scrollView: UIScrollView, at offset: CGFloat) -> Bool {
        offset > end(of: scrollView, growth: 0) + 1
            || offset < -scrollView.adjustedContentInset.top - 1
    }

    /// Watches an animated scroll of the app, and follows the end once the scroll has stopped at the end
    /// that the content had when it began.
    ///
    /// The app has scrolled to the end then, although a document has grown meanwhile. UIKit still animates
    /// when it reports the last step, so the views look again in the next frame.
    private func watchAnimatedScroll(of scrollView: UIScrollView) {
        guard isAnimatedScrollAtEnd(in: scrollView), !isWaitingForAnimatedScroll else {
            return
        }
        isWaitingForAnimatedScroll = true
        NextFrame.main.schedule { [weak self, weak scrollView] in
            self?.isWaitingForAnimatedScroll = false
            guard let self, let scrollView, isAnimatedScrollAtEnd(in: scrollView) else {
                return
            }
            guard !scrollView.isScrollAnimating, let scroll = animatedScroll else {
                watchAnimatedScroll(of: scrollView)
                return
            }
            animatedScroll = nil
            followsEnd = true
            lastEnd = Self.end(of: scrollView, growth: 0)
            rowsAtEnd = noteRowsAtEnd(of: scrollView, count: scroll.rowCount)
            returnToEnd()
        }
    }

    /// Returns whether an animated scroll of the app has reached the end that the content had when it
    /// began.
    ///
    /// If rows above the reader take other heights, UIKit keeps the first row on screen in place and moves
    /// the target of its animation with that row (iOS 26.5 and 27.2 simulators, 2026-12-30).
    private func isAnimatedScrollAtEnd(in scrollView: UIScrollView) -> Bool {
        if animatedScroll == nil, scrollView.isScrollAnimating {
            animatedScroll = AnimatedScroll(
                end: Self.end(of: scrollView, growth: 0),
                rowCount: scrollView.numberOfRows
            )
        }
        guard var scroll = animatedScroll else {
            return false
        }
        if let cell = scroll.cell, scroll.indexPath == Self.indexPath(of: cell, in: scrollView) {
            scroll.end += cell.frame.minY - scroll.top
        }
        let isAtEnd = scrollView.contentOffset.y >= scroll.end - 1
        guard isAtEnd || scrollView.isScrollAnimating, isAnimationOfUIKit != true, !leavesEndToHost,
            !isTouched(scrollView), !scrollView.isDecelerating
        else {
            animatedScroll = nil
            return false
        }
        scroll.cell = Self.firstCell(in: scrollView)
        scroll.indexPath = scroll.cell.flatMap { Self.indexPath(of: $0, in: scrollView) }
        scroll.top = scroll.cell?.frame.minY ?? 0
        animatedScroll = scroll
        return isAtEnd
    }

    /// Returns the first visible cell of a collection view or a table view, or `nil` if no cell is in the
    /// visible area.
    ///
    /// It reads the subviews, because the list can be in the middle of an update.
    private static func firstCell<Cell: UIView>(in scrollView: UIScrollView) -> Cell? {
        scrollView.subviews.lazy
            .filter { $0 is UITableViewCell || $0 is UICollectionViewCell }
            .compactMap { $0 as? Cell }
            .filter { !$0.isHidden && $0.frame.intersects(scrollView.bounds) }
            .min { $0.frame.minY < $1.frame.minY }
    }

    /// Returns the row that a cell of a collection view or a table view shows, or `nil` if it shows none.
    private static func indexPath(of cell: UIView, in scrollView: UIScrollView) -> IndexPath? {
        (cell as? UITableViewCell).flatMap { (scrollView as? UITableView)?.indexPath(for: $0) }
            ?? (cell as? UICollectionViewCell)
            .flatMap { (scrollView as? UICollectionView)?.indexPath(for: $0) }
    }

    /// Notes a step of UIKit's scroll back to the end or to the top, which begins as the content of a
    /// collection view gets shorter.
    ///
    /// UIKit reports the size of the content after each step. It has moved the offset by the growth of rows
    /// above the reader before it reports their new height.
    private func noteReturn(of scrollView: UIScrollView, hasContentChanged: Bool) {
        guard scrollView is UICollectionView, isAnimationOfUIKit == true else {
            return
        }
        let offset = scrollView.contentOffset.y
        guard let earlierOffset = returnOfUIKit?.offset else {
            let top = -scrollView.adjustedContentInset.top
            returnOfUIKit = ReturnToEdge(
                startTime: CACurrentMediaTime(),
                start: offset,
                edge: offset < top ? top : Self.end(of: scrollView, growth: 0),
                offset: offset
            )
            return
        }
        if hasContentChanged {
            returnOfUIKit?.move(by: offset - earlierOffset)
            returnOfUIKit?.hasContentChanged = true
        } else {
            returnOfUIKit?.offset = offset
        }
        if returnOfUIKit?.isOvertaken(at: CACurrentMediaTime()) == true {
            isAnimationOfUIKit = false
            returnOfUIKit = nil
        }
    }

    /// Ends the animation that UIKit itself started in a table view if the views will scroll to the
    /// end, or if the reader follows the end and is not past it.
    ///
    /// It ends before the app can start one of its own, which would look the same. It would also go
    /// on to an offset that belongs to earlier heights of the rows, which can be above the end
    /// (iOS 26.5 and 27.2 simulators, 2026-12-25).
    private func endAnimationOfUIKit(in scrollView: UIScrollView) {
        guard isAnimationOfUIKit == true, scrollView is UITableView,
            pendingLayout != nil && hasFollowedHeight
                || followsEnd && !isPastEnd(of: scrollView)
        else {
            return
        }
        scrollView.stopScrollingAndZooming()
        isAnimationOfUIKit = nil
    }

    /// Notes the number of rows of a collection view.
    private func noteRowCount(of scrollView: UIScrollView) {
        earlierRowCount = Self.rowCount(of: scrollView)
    }

    /// Returns the number of rows in a collection view, which is 0 for any other scroll view.
    private static func rowCount(of scrollView: UIScrollView) -> Int {
        guard let list = scrollView as? UICollectionView else {
            return 0
        }
        return (0..<list.numberOfSections).reduce(0) { $0 + list.numberOfItems(inSection: $1) }
    }

    /// Scrolls to the text that the place moves with if new heights of rows above it push its row
    /// off the screen.
    ///
    /// The collection view hides the row's cell in the same layout pass, so the view in it cannot
    /// scroll there later.
    private func followRowOffScreen(in list: UICollectionView) {
        stopMovingWithTextOfOtherView(in: list)
        guard let view = viewWithText, let cell = view.enclosingCell as? UICollectionViewCell,
            !cell.isHidden, let indexPath = list.indexPath(for: cell),
            let row = list.collectionViewLayout.layoutAttributesForItem(at: indexPath)?.frame,
            !row.intersects(list.bounds)
        else {
            return
        }
        followedRow = indexPath
        Task { [weak self] in
            self?.followedRow = nil
            self?.anchorBeforeMove?.followedRow = nil
        }
        let earlierOffset = offset
        offset =
            offset(ofTextIn: view, in: list) + view.moveWithCellHeight + row.minY
            - cell.frame.minY
        if isAtOtherWidth(than: list) {
            distanceMovedAtOtherWidth += offset - earlierOffset
        }
        isScrolling = true
        defer { isScrolling = false }
        let target = target(in: list, shift: 0, growth: 0, hasSelection: false)
        endReturnOfUIKit(in: list, before: target)
        list.contentOffset.y = target
        observedOffset = list.contentOffset.y
    }

    /// Returns the place before a move of the offset, or `nil` if the reader makes the move or the
    /// place is only an offset.
    ///
    /// A reader inside a document keeps that text as the place, because other content of its row,
    /// such as a row of buttons, can grow below them. UIKit then moves the offset as if it grew
    /// above them.
    ///
    /// Several moves without a change of the content size in between count as one. A scroll by the app
    /// that took the reader to the end does not count with the moves after it.
    private func anchorBeforeMove(in scrollView: UIScrollView) -> AnchorBeforeMove? {
        guard let list = scrollView as? UICollectionView, !list.isTracking, !list.isDecelerating,
            let observedOffset
        else {
            return nil
        }
        let distance = list.contentOffset.y - observedOffset
        let wentPastEnd =
            isScrollToEndUnfinished && isPastEnd(of: scrollView)
            && !isGrowth(
                distance,
                from: observedOffset,
                among: changedRows(in: list),
                in: list
            )
        let undoesScroll = list.contentOffset.y == offsetBeforeMove
        if var earlier = anchorBeforeMove, !followsEnd || earlier.followsEnd {
            earlier.distance += distance
            earlier.wentPastEnd = wentPastEnd
            earlier.undoesScroll = undoesScroll
            return earlier
        }
        stopMovingWithTextOfOtherView(in: scrollView)
        let isAtEnd = followsEnd || wasAtEnd == true
        let view = viewWithText ?? (isAtEnd ? nil : viewInFirstVisibleRow(in: scrollView))
        guard followsEnd || takesNextChange || view != nil || placeInRow != nil else {
            return nil
        }
        return AnchorBeforeMove(
            distance: distance,
            offset: offset,
            offsetOfScrollView: observedOffset,
            followsEnd: followsEnd,
            takesNextChange: takesNextChange,
            viewWithText: view,
            rowWithText: view?.enclosingCell?.frame,
            isAnchorFromNewWidth: view?.layout?.isAnchorFromNewWidth ?? false,
            anchor: view?.layout?.anchor ?? 0,
            rowCount: viewWithText == nil ? Self.rowCount(of: scrollView) : rowCount,
            followedRow: viewWithText == nil ? nil : followedRow,
            placeInRow: placeInRow,
            rowsAtEnd: rowsAtEnd,
            wait: wait,
            wentPastEnd: wentPastEnd,
            undoesScroll: undoesScroll
        )
    }

    /// Returns the Markdown view whose row a reader at the place saw at the top of the visible area, or
    /// `nil` if the text of the view was not on screen or the content of another row was above it.
    ///
    /// The place is the content offset, which can lie behind a bar. The reader does not see the text
    /// there. A row has a margin above its text, so the text of a row that begins at the top of the
    /// visible area starts a little lower.
    private func viewInFirstVisibleRow(in scrollView: UIScrollView) -> MarkdownSurfaceView? {
        let top = scrollView.adjustedContentInset.top
        guard let view = firstViewWithVisibleText(in: scrollView) else {
            return nil
        }
        let change = Self.changeOfRow(
            with: view,
            in: scrollView,
            since: notedRows(in: scrollView)
        )
        let isInFirstRow =
            (view.enclosingCell?.frame.minY).map { $0 - change.distance <= offset + top + 1 }
            ?? false
        let distance = view.distanceOfText(
            below: offsetBeforeGrowth + top,
            in: scrollView,
            change: change
        )
        return isInFirstRow || distance == 0 ? view : nil
    }

    /// Returns the Markdown view whose text a reader at the place saw first below the top of the
    /// visible area, or `nil` if the reader saw no document.
    private func firstViewWithVisibleText(in scrollView: UIScrollView) -> MarkdownSurfaceView? {
        let top = offsetBeforeGrowth + scrollView.adjustedContentInset.top
        let earlierRows = notedRows(in: scrollView)
        let distances = views.allObjects.compactMap { view in
            let change = Self.changeOfRow(with: view, in: scrollView, since: earlierRows)
            return view.distanceOfText(below: top, in: scrollView, change: change)
                .map { (view: view, distance: $0) }
        }
        return distances.min { $0.distance < $1.distance }?.view
    }

    /// The offset of the place without the distance that views have scrolled for rows that have still
    /// to grow.
    private var offsetBeforeGrowth: CGFloat {
        views.allObjects.reduce(offset) { $0 - $1.distanceScrolledBeforeCell }
    }

    /// What has changed in a row since the rows on screen were noted.
    ///
    /// Without an animation, UIKit gives a cell its new height around its center before it moves the offset. The
    /// cell takes its new place only after that (iOS 26.5 and 27.2 simulators, 2027-01-01).
    struct RowChange {
        /// The points by which the row has moved down.
        var distance: CGFloat = 0

        /// The points by which the cell has grown.
        var growth: CGFloat = 0
    }

    /// Returns what has changed in the row of a view since some rows were noted, or no change if its row is not
    /// among them.
    private static func changeOfRow(
        with view: MarkdownSurfaceView,
        in scrollView: UIScrollView,
        since earlierRows: [IndexPath: CGRect]?
    ) -> RowChange {
        guard let earlierRows, let list = scrollView as? UICollectionView,
            let cell = view.enclosingCell as? UICollectionViewCell,
            let earlier = list.indexPath(for: cell).flatMap({ earlierRows[$0] })
        else {
            return RowChange()
        }
        let growth = cell.bounds.height - earlier.height
        return RowChange(
            distance: cell.frame.minY - earlier.minY,
            growth: abs(growth) < 0.5 ? 0 : growth
        )
    }

    /// A row that has another height in the layout than before.
    private struct ChangedRow {
        let cell: UICollectionViewCell

        /// The top of the row before the change.
        let earlierTop: CGFloat

        /// The bottom of the row before the change.
        let earlierBottom: CGFloat

        /// The points by which the row grows.
        let growth: CGFloat
    }

    /// Returns the rows on screen, from top to bottom, that have another height in the layout that the
    /// collection view shows next.
    private func changedRows(in list: UICollectionView) -> [ChangedRow] {
        let noted = notedRows(in: list)
        return list.visibleCells
            .compactMap { cell -> ChangedRow? in
                guard let indexPath = list.indexPath(for: cell),
                    let row = list.collectionViewLayout.layoutAttributesForItem(at: indexPath)
                else {
                    return nil
                }
                let earlier =
                    noted?[indexPath]
                    ?? CGRect(origin: cell.frame.origin, size: cell.bounds.size)
                return ChangedRow(
                    cell: cell,
                    earlierTop: earlier.minY,
                    earlierBottom: earlier.maxY,
                    growth: row.size.height - earlier.height
                )
            }
            .filter { $0.growth != 0 }
            .sorted { $0.earlierTop < $1.earlierTop }
    }

    /// The frames of the rows on screen at one time.
    private struct RowFrames {
        /// The number of rows in the collection view.
        ///
        /// With another number, the index paths can belong to other rows.
        let count: Int

        let frames: [IndexPath: CGRect]
    }

    /// The rows on screen before a cell is told without an animation to measure its content again, or `nil` at
    /// any other time.
    private var rowsBeforeNewHeights: RowFrames?

    /// How often a cell was told without an animation to measure its content again.
    private var newHeightCount = 0

    /// Returns the frames in ``rowsBeforeNewHeights``, or `nil` if the list has another number of rows since.
    private func notedRows(in scrollView: UIScrollView) -> [IndexPath: CGRect]? {
        rowsBeforeNewHeights.flatMap {
            $0.count == Self.rowCount(of: scrollView) ? $0.frames : nil
        }
    }

    /// Notes the frames of the rows on screen before a view tells its cell without an animation to measure its
    /// content again.
    ///
    /// UIKit then gives the cell the new height before it moves the offset, so the cell does not tell any more
    /// by how much its row grows (iOS 26.5 and 27.2 simulators, 2026-12-31). The list takes the heights in the
    /// next layout pass, which can run in the next frame after its display links. The note therefore ends a
    /// frame after that of the last such request.
    func noteRowsBeforeNewHeights(in scrollView: UIScrollView) {
        guard let list = scrollView as? UICollectionView else {
            return
        }
        rowsBeforeNewHeights = rowsBeforeNewHeights ?? Self.framesOfRows(in: list)
        newHeightCount += 1
        let count = newHeightCount
        NextFrame.main.schedule { [weak self] in
            NextFrame.main.schedule { [weak self] in
                guard let self, newHeightCount == count else {
                    return
                }
                rowsBeforeNewHeights = nil
            }
        }
    }

    /// Returns the frames of the rows on screen in the layout.
    private static func framesOfRows(in list: UICollectionView) -> RowFrames {
        let frames = list.subviews.lazy
            .compactMap { $0 as? UICollectionViewCell }
            .filter { !$0.isHidden }
            .compactMap { list.indexPath(for: $0) }
            .reduce(into: [IndexPath: CGRect]()) { frames, indexPath in
                frames[indexPath] =
                    list.collectionViewLayout.layoutAttributesForItem(at: indexPath)?.frame
            }
        return RowFrames(count: rowCount(of: list), frames: frames)
    }

    /// Notes a change of the scroll view's content size, and restores the place if the collection
    /// view moved its offset only because rows above the reader took new heights.
    ///
    /// UIKit moves the offset first, by the growth of the rows that begin at or above the top of
    /// the visible area. It then changes the size of the content by the growth of every row. A
    /// reader who followed the end before the move still does. A move from before a new width does not
    /// tell anything about the rows at that width, so it does not count there.
    ///
    /// UIKit also moves the offset first when it finishes a scroll by the app to a row below others
    /// that it has only estimated (iOS 26.5 simulator, 2026-12-28). Until then, that scroll stops at the
    /// end of the content, as if the reader followed it. If the offset is above the new end, the
    /// reader does not follow it. A reader who was at the end before does, because the app can add a
    /// row below them while one above grows.
    ///
    /// A table view moves its offset first too, when rows above the reader take new heights and when
    /// it scrolls to a row below others that it has only estimated. Whether the reader is at its end
    /// shows only at the new size, so the place looks again there. At a new width it waits for
    /// ``takeNewWidth(of:)`` instead, because the rows have still to take their heights.
    ///
    /// A table view or a SwiftUI `List` that bounces back from farther past its end than the content
    /// grows moves to the new end itself. The rest of the bounce would then push it out again, so the
    /// next scroll ends the bounce (iOS 27.2 simulator, 2026-12-24).
    ///
    /// While a table view takes the size of an inserted row, UIKit starts an animated scroll of its
    /// own. It goes nowhere, or away from the end by the height that the content lost (iOS 27.2
    /// simulator, 2026-12-24). It ends here if the views will scroll to the end, so that every
    /// animated scroll that runs later is the app's.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - isPrior: Whether the size is about to change. Otherwise it has changed.
    func contentSizeChanges(in scrollView: UIScrollView, isPrior: Bool) {
        lookForPlaceInRow(of: scrollView)
        watchAnimatedScroll(of: scrollView)
        guard !isPrior else {
            if heightBeforeResize == nil {
                noteOpening(of: scrollView)
            }
            if leavesEndToHost, followsEnd {
                noteEnd(of: scrollView)
            }
            noteRowsAtEndAgain(of: scrollView)
            noteRemovedRow(of: scrollView)
            if staysInPlace(in: scrollView) {
                scrollsAfterContentGrows = false
            }
            noteStartOfAnimation(of: scrollView, at: scrollView.contentOffset.y)
            if let table = scrollView as? UITableView {
                if heightBeforeResize == nil {
                    noteRowsOfReaderAtEnd(of: table)
                }
                noteAnimation(of: table)
                returnToEndAfterLayout(of: table)
                if followsContentHeight {
                    pendingLayout?.followedHeight = true
                }
            }
            if heightBeforeResize == nil {
                topBeforeResize = -scrollView.adjustedContentInset.top
            }
            heightBeforeResize = heightBeforeResize ?? scrollView.contentSize.height
            return
        }
        guard let heightBeforeResize else {
            return
        }
        takeNewTop(of: scrollView)
        noteOpening(of: scrollView)
        waitForLaterDocument(in: scrollView)
        if takesNextChange {
            takePlaceAtNextFrame(in: scrollView)
        }
        noteAnimation(of: scrollView)
        noteReturn(
            of: scrollView,
            hasContentChanged: scrollView.contentSize.height != heightBeforeResize
        )
        self.heightBeforeResize = nil
        if scrollView.contentSize.height != heightBeforeResize {
            movesInPass = nil
        }
        defer {
            noteWhetherAtEnd(of: scrollView)
            if let list = scrollView as? UICollectionView, rowsBeforeNewHeights != nil {
                rowsBeforeNewHeights = Self.framesOfRows(in: list)
            }
        }
        latestGrowthInTurn = scrollView.contentSize.height - heightBeforeResize
        let movedInTurnOfTable = movedInTurnOfTable(scrollView)
        guard !returnToPlaceInRow(of: scrollView), !movedInTurnOfTable else {
            anchorBeforeMove = nil
            recognizedGrowth = 0
            return
        }
        if scrollView is UITableView, !followsEnd, !takesNextChange,
            scrollView.contentOffset.y == offset, !isAtOtherWidth(than: scrollView)
        {
            take(from: scrollView)
        }
        endAnimationOfUIKit(in: scrollView)
        let end = Self.end(of: scrollView, growth: 0)
        if followsEnd, scrollView.isDecelerating, offset > lastEnd + 1,
            abs(scrollView.contentOffset.y - end) < 1
        {
            offset = end
            lastEnd = end
            movedToEndInBounce = true
        }
        let earlier = isAtOtherWidth(than: scrollView) ? nil : anchorBeforeMove
        let movedWithRowOfText = movedWithRowOfText(since: earlier, in: scrollView)
        anchorBeforeMove = nil
        guard !returnToPlaceInRow(of: scrollView, before: earlier) else {
            recognizedGrowth = 0
            return
        }
        if let earlier, let list = scrollView as? UICollectionView {
            let top =
                list.contentOffset.y - recognizedGrowth - earlier.distance
                + list.adjustedContentInset.top
            let growth = list.contentSize.height - heightBeforeResize - recognizedGrowth
            let growthBelow = changedRows(in: list)
                .reduce(0) { $0 + ($1.earlierTop > top ? $1.growth : 0) }
            let isAtEnd =
                list.contentOffset.y >= Self.end(of: list, growth: 0) - 1
                && !wentUpWithNewRows(since: earlier, in: list)
            let growthAbove = growth - growthBelow
            let isMoveForRows =
                movedWithRowOfText
                || abs(growthAbove) > 0.1 && abs(earlier.distance - growthAbove) < 1
                    && !isRowWithTextUnchanged(since: earlier, in: list)
            let isScrollOfApp = earlier.takesNextChange && earlier.distance > 1 && !isMoveForRows
            if isMoveForRows
                || (earlier.followsEnd || earlier.takesNextChange) && isAtEnd && !isScrollOfApp
            {
                offset = earlier.offset + earlier.distance
                followsEnd = earlier.followsEnd
                if isMoveForRows {
                    if isInTurn {
                        noteMove(from: earlier.offsetOfScrollView, in: list)
                    }
                    rowsAtEnd = earlier.rowsAtEnd
                    wait = followsOtherContent ? nil : earlier.wait
                }
                takesNextChange = earlier.takesNextChange
                viewWithText = earlier.viewWithText
                viewWithText?.layout?.isAnchorFromNewWidth = earlier.isAnchorFromNewWidth
                viewWithText?.layout?.anchor = earlier.anchor
                rowCount = earlier.rowCount
                followedRow = earlier.followedRow
            } else if isScrollOfApp && isAtEnd {
                if takesNextChange {
                    take(from: list)
                    followsEnd = followsEnd || isPastEnd(of: list)
                    waitForEndOfScroll()
                }
            } else if earlier.wentPastEnd, isScrollToEndUnfinished {
                take(from: list)
            } else if latestGrowthInTurn == 0, earlier.undoesScroll {
                anchorBeforeMove = earlier
            }
        }
        recognizedGrowth = 0
        if leavesEndToHost, followsEnd {
            lastEnd = min(lastEnd, scrollView.contentOffset.y)
        }
        let growth = scrollView.contentSize.height - heightBeforeResize
        if growth != 0 {
            isScrollToEndUnfinished =
                isScrollToEndUnfinished && scrollView.contentOffset.y >= end - 1
            if scrollsAfterContentGrows || isSettlingAtNewWidth || keepsEndAtNewWidth
                || isInTurn && !scrollView.isListOrTable
            {
                if followsEnd || scrollsAfterContentGrows {
                    returnToPlace()
                }
                scrollsAfterContentGrows = false
            } else if followsOtherContent || awaitsRowHeight {
                followOtherContent(in: scrollView, growth: growth)
            }
        }
        guard viewWithText != nil, let list = scrollView as? UICollectionView else {
            return
        }
        if Self.rowCount(of: list) == rowCount || movedWithRowOfText {
            rowCount = Self.rowCount(of: list)
            followRowOffScreen(in: list)
        } else {
            viewWithText = nil
        }
    }

    /// Returns whether the list moved its offset by as much as the row with the reader's text moves in the
    /// layout.
    ///
    /// A layout of the app does so when the app adds rows above, for example earlier messages. The text then
    /// stays where it is on screen. An app that scrolls to another row does not move the offset by just that
    /// distance.
    private func movedWithRowOfText(
        since earlier: AnchorBeforeMove?,
        in scrollView: UIScrollView
    ) -> Bool {
        guard let earlier, let earlierFrame = earlier.rowWithText,
            let list = scrollView as? UICollectionView,
            let frame = frameOfRowWithText(since: earlier, in: list)
        else {
            return false
        }
        let distance = frame.minY - earlierFrame.minY
        return abs(distance) > 0.5 && abs(earlier.distance - distance) < 1
    }

    /// Returns the frame in the layout of the row that had the reader's text before a move of the offset.
    private func frameOfRowWithText(
        since earlier: AnchorBeforeMove,
        in list: UICollectionView
    ) -> CGRect? {
        guard let cell = earlier.viewWithText?.enclosingCell as? UICollectionViewCell,
            let indexPath = list.indexPath(for: cell)
        else {
            return nil
        }
        return list.collectionViewLayout.layoutAttributesForItem(at: indexPath)?.frame
    }

    /// Returns whether the list moved up after the app added rows that a reader at the end does not
    /// follow.
    ///
    /// After `reloadData`, a collection view first goes to its top and estimates every row. The content
    /// can then fit on the screen, so its top is its end, but the reader was at the end of fewer rows.
    private func wentUpWithNewRows(
        since earlier: AnchorBeforeMove,
        in list: UICollectionView
    ) -> Bool {
        guard earlier.distance < 0, !followsOtherContent, let rowsAtEnd = earlier.rowsAtEnd else {
            return false
        }
        return rowsAtEnd.count < list.numberOfRows
    }

    /// Returns whether the row with the text that the reader saw before a move has the same place and
    /// height in the content as it had then.
    ///
    /// New heights of rows above the reader move that row, or are its own height. If it stays as it
    /// was, UIKit has moved the offset for another reason.
    private func isRowWithTextUnchanged(
        since earlier: AnchorBeforeMove,
        in list: UICollectionView
    ) -> Bool {
        guard let earlierFrame = earlier.rowWithText,
            let frame = frameOfRowWithText(since: earlier, in: list)
        else {
            return false
        }
        return abs(frame.minY - earlierFrame.minY) < 0.1
            && abs(frame.height - earlierFrame.height) < 0.1
    }

    /// Scrolls to the end after other content changed its height, unless that height was only an
    /// estimate.
    ///
    /// A `LazyVStack` gives a row that appears with an animation the height of an average row. A
    /// scroll to that end builds the row, the content shrinks at once, and the row leaves the
    /// screen again. The stack then goes back to its estimate, so it would never settle (iOS 27.2
    /// simulator, 2026-12-24). The views therefore leave content that shrinks right after they
    /// scrolled to its end alone until a document changes.
    private func followOtherContent(in scrollView: UIScrollView, growth: CGFloat) {
        guard !(scrollView is UITableView) else {
            return
        }
        guard growth > 0 || offsetBeforeMove == nil || scrollView is UICollectionView else {
            followsOtherContent = false
            return
        }
        returnToEnd()
    }

    /// Scrolls to the end of a table view once it has laid out its rows, if the reader followed the
    /// end before its content changed its height.
    ///
    /// UIKit sets the offset several times while it inserts and lays out rows, and it undoes every
    /// scroll that a view makes meanwhile, but it keeps the first visible row in place. A scroll by
    /// the app moves that row. So once the main actor has finished its current work, the table view
    /// lays out its rows, and the place looks where the row is. A table view past its end has not
    /// been scrolled by the app either.
    ///
    /// UIKit can put the offset back once more in the next layout pass, for example if a row went
    /// away shortly before (iOS 27.2 simulator, 2026-12-24). That pass therefore follows at once,
    /// so ``undidMove(_:isReported:)`` can tell it from a scroll by the app, and no frame shows the
    /// old offset. Rows that come on screen in it can change the height of the content again, and the
    /// views then scroll once more in the same way. The task keeps the place alive, because no row
    /// with a Markdown view may be on screen by then.
    ///
    /// The app can add a row in the same moment as the text of a document, and the views learn of
    /// the text only after the content has changed its height. So whether they follow the end is
    /// known only once the main actor has finished. UIKit also does not report every move of the
    /// offset, so the place takes the offset as seen once the row turns out to be in place.
    ///
    /// The view of a new row appears only as the table view lays out its rows, so whether its text still grows
    /// is known only after that. If no text grows, a reader above the end stays there and waits for one.
    private func returnToEndAfterLayout(of table: UITableView) {
        guard pendingLayout == nil, followsEnd, !isTouched(table), !table.isDecelerating else {
            return
        }
        pendingLayout = PendingLayout(firstCells: [FirstCell(of: table)])
        Task { [weak table] in
            let isUnmoved = table.map { layoutRows(of: $0) } ?? false
            let followsHeight = hasFollowedHeight
            pendingLayout = nil
            guard let table, isUnmoved else {
                return
            }
            followsEnd = true
            observedOffset = table.contentOffset.y
            guard followsHeight else {
                offset = table.contentOffset.y
                if offset < Self.end(of: table, growth: 0) - 1 {
                    wait = wait ?? Wait(views: views)
                }
                return
            }
            let hasSelection = views.allObjects.contains { $0.hasSelection(in: table) }
            scroll(table, by: 0, hasSelection: hasSelection)
            isPerformingLayoutAfterScroll = true
            table.layoutIfNeeded()
            isPerformingLayoutAfterScroll = false
        }
    }

    /// Lays out the rows of a table view whose content changed its height, and returns whether neither the
    /// reader nor the app has scrolled it since.
    ///
    /// UIKit can undo a scroll by the app in this layout pass, which puts the first visible row back
    /// in its place. The offset has then changed since the row was out of place. If UIKit has moved
    /// the rows instead, the offset is still the same.
    ///
    /// The table view also lays out its rows if a document has started over meanwhile, because the
    /// next change of a document then takes the place from the offset that this pass leaves.
    private func layoutRows(of table: UITableView) -> Bool {
        guard !table.isDecelerating else {
            return false
        }
        table.layoutIfNeeded()
        noteAnimation(of: table)
        guard let pendingLayout, isAnimationOfUIKit != false else {
            return false
        }
        if let offset = pendingLayout.offsetWithRowOutOfPlace, offset != table.contentOffset.y {
            return false
        }
        return isFirstRowInPlace(in: table)
    }

    /// Returns whether the first visible row of a table view is where UIKit leaves it when the content
    /// changes its height, or the table view is past its end.
    private func isFirstRowInPlace(in table: UITableView) -> Bool {
        let cells = pendingLayout?.firstCells ?? []
        return cells.contains { $0.isInPlace(in: table) } || isPastEnd(of: table)
    }

    /// Returns whether the latest move of the offset is the one that a collection view makes when
    /// rows that begin at or above the top of the visible area take new heights.
    ///
    /// UIKit moves the offset by the whole difference of the heights before it resizes the rows, as
    /// if the change were above the reader. In a long document, the change can lie below them. The
    /// views know where it lies, so they return to the reader's place and scroll by the distance
    /// that the text there moved.
    ///
    /// A view can scroll for its new height before its row takes it. That can move a row off the
    /// screen or bring another one there, so UIKit does not always count every row that begins above
    /// the reader (iOS 26.5 simulator, 2026-12-25). Any of these rows that follow each other and whose
    /// growth adds up to the distance therefore count. The layout already has the new height of such a
    /// row. If it still has the old one, the app has scrolled.
    ///
    /// The app can change other content of a row in the same moment, such as a status line that goes
    /// away as the text grows. The growth of the documents then does not add up to the distance, but
    /// that of the rows does.
    ///
    /// The move can bring another row on screen, which then takes a new height too. The place
    /// therefore moves with the first text that the reader sees from here on. That text has not moved
    /// yet, although views above it can already have scrolled for their growth.
    ///
    /// The place stays an offset if only the row of that text got taller, as the row of a streaming
    /// document does. Its cell first centers the taller document. A place that moved with the text
    /// would go up by half of the growth and back, which can bring the row above on screen for a
    /// moment.
    ///
    /// Every view reports each move. After the first report the offset has not moved any more, so
    /// the other reports return `true` and change nothing.
    private func movedWithRowHeights(_ scrollView: UIScrollView) -> Bool {
        guard let list = scrollView as? UICollectionView, let observedOffset else {
            return false
        }
        let distance = scrollView.contentOffset.y - observedOffset
        guard distance != 0 else {
            return true
        }
        if viewWithText != nil, movedBackFromEarlyEnd(by: distance) {
            noteMove(from: observedOffset, in: scrollView)
            viewWithText?.returnToScrollAnchor()
            return true
        }
        let top = observedOffset + scrollView.adjustedContentInset.top
        lazy var resizedRows = changedRows(in: list)
        let changed = views.allObjects
            .compactMap { view -> (view: MarkdownSurfaceView, rowTop: CGFloat)? in
                guard let cell = view.enclosingCell, cell.frame.minY <= top,
                    view.growthBeforeCell != 0, resizedRows.contains(where: { $0.cell === cell })
                else {
                    return nil
                }
                return (view, cell.frame.minY)
            }
            .sorted { $0.rowTop < $1.rowTop }
            .map(\.view)
        guard let resized = Self.views(in: changed, thatGrewBy: distance) else {
            return movedWithRows(resizedRows, by: distance, in: list)
        }
        let growth = resized.reduce(0) { $0 + $1.growthBeforeCell }
        awaitsContentSize = true
        recognizedGrowth += growth
        noteMoveInPass(of: scrollView, from: observedOffset)
        noteMove(from: observedOffset, in: scrollView)
        if !followsEnd, viewWithText == nil, let view = firstViewWithVisibleText(in: scrollView),
            distance < 0 || resized.contains(where: { $0.enclosingCell !== view.enclosingCell })
        {
            startMovingWithText(of: view, in: scrollView)
        }
        for view in resized {
            view.returnToScrollAnchor()
        }
        return true
    }

    /// Returns whether a list has moved its offset itself because it estimates rows again, and scrolls to
    /// the end then.
    ///
    /// A SwiftUI `List` estimates a row that takes the place of another one with an animation, and every
    /// row if the app adds one without an animation. It can also estimate every row again when the phone
    /// has turned back (iOS 27.2 simulator, 2026-12-31). It first moves the offset up to the end of these
    /// estimates. Once it knows the heights, it puts the rows back where they were on screen, and that is
    /// above the end if a row has grown (iOS 27.2 simulator, 2026-12-30). If the app has scrolled, the rows
    /// are somewhere else.
    ///
    /// If the app has removed the row, UIKit can go to the end of the other rows, also with an animation, and
    /// start a scroll to the top there (iOS 26.5 and 27.2 simulators, 2026-12-31). The place takes that end like
    /// any other, which stops the scroll.
    private func movedWithEstimates(_ scrollView: UIScrollView) -> Bool {
        noteRemovedRow(of: scrollView)
        let earlierRows = rowsBeforeEstimates
        rowsBeforeEstimates = nil
        guard followsEnd, let list = scrollView as? UICollectionView, let observedOffset,
            !isTouched(list), !list.isDecelerating
        else {
            return false
        }
        if let earlierRows, earlierRows.rows.isEmpty,
            list.contentOffset.y >= Self.end(of: list, growth: 0) - 1
        {
            rowsBeforeEstimates = earlierRows
            return false
        }
        if let earlierRows, earlierRows.isOneInPlace(in: list) {
            rowsBeforeEstimates = earlierRows
        } else {
            guard followsOtherContent || isInTurn,
                let keptRows = rowsKeptInEstimates(from: observedOffset, in: list)
            else {
                return false
            }
            let rows = keptRows.copy(in: list)
            if earlierRows == nil {
                heightAfterReload = nil
            }
            rowsBeforeEstimates = rows
            forgetAfterNextFrame(rows, in: list)
        }
        guard list.contentOffset.y == observedOffset || isMoveOfUIKitAfterReload(in: list) else {
            rowsBeforeEstimates = nil
            return false
        }
        offset = list.contentOffset.y
        returnToEnd()
        return true
    }

    /// Returns whether one more move that puts a row of a collection view back can be UIKit's.
    ///
    /// An app that holds the offset puts the rows back after every scroll of the views, so only the first moves
    /// at one height of the content count. They count again once ``rowsBeforeEstimates`` has been cleared.
    private func isMoveOfUIKitAfterReload(in list: UICollectionView) -> Bool {
        if list.contentSize.height != heightAfterReload {
            heightAfterReload = list.contentSize.height
            movesAfterReload = 0
        }
        movesAfterReload += 1
        return movesAfterReload <= Self.largestMoveCountAfterReload
    }

    /// Returns the rows of which a collection view will keep one in place, if it has just moved for estimates of
    /// its rows, or `nil` if the app has scrolled.
    ///
    /// The list goes up from a content offset to the end of the estimates. If the app has added rows that fill
    /// the screen, one of the rows is in place at once instead (iOS 27.2 simulator, 2026-12-31). After
    /// `reloadData`, the list can also come back down in several steps, each to the end of the rows that have
    /// their heights by then, and the content can have its new size before the list moves (iOS 27.2 simulator,
    /// 2027-01-01).
    ///
    /// The content also has its new size if a row is replaced or gets another place while others take new
    /// heights. The list first goes down by the growth of all of them, and then up until the last one is back in
    /// place (iOS 27.2 simulator, 2027-01-01).
    private func rowsKeptInEstimates(
        from offset: CGFloat,
        in list: UICollectionView
    ) -> RowsOnScreen? {
        noteReload(of: list)
        let hasReloaded = rowsOfReaderAtEnd.contains(where: \.isBeforeReload)
        guard hasReloaded || list.contentOffset.y < offset else {
            return nil
        }
        let growth = Self.growthOfLayout(of: list)
        guard hasReloaded || abs(growth) >= 1 || rowsBeforeNewHeights != nil else {
            return nil
        }
        let isAtEnd = abs(list.contentOffset.y - Self.end(of: list, growth: growth)) < 1
        return rowsOfReaderAtEnd.last { $0.isOneInPlace(in: list) }
            ?? (isAtEnd ? rowsOfReaderAtEnd.last : nil)
    }

    /// Notes that the app has removed the last row that a reader at the end saw.
    ///
    /// UIKit has no row to put back after `reloadData` then and leaves the offset past the end of the estimates
    /// (iOS 26.5 and 27.2 simulators, 2026-12-31). The views scroll to the end, where the cells get the documents
    /// of other rows.
    private func noteRemovedRow(of scrollView: UIScrollView) {
        guard followsEnd, followsOtherContent, let list = scrollView as? UICollectionView,
            rowsOfReaderAtEnd.contains(where: { $0.isLastRowMissing(in: list) })
        else {
            return
        }
        for rows in rowsOfReaderAtEnd {
            rows.removeMissingRows(in: list)
        }
        let noRows = RowsOnScreen(rows: [], of: list)
        rowsBeforeEstimates = noRows
        forgetAfterNextFrame(noRows, in: list)
    }

    /// Returns whether a table view has put the reader's row back in place after `reloadData`, and goes to the
    /// end then if a document has grown.
    ///
    /// The table view estimates all rows again, and then UIKit puts the first row on screen back where it was
    /// before `reloadData`. The views can have scrolled to the end in the same layout pass by then, and the row
    /// can have kept its place in the content. UIKit does not always report the move, and it can make it twice in
    /// a pass (iOS 26.5 and 27.2 simulators, 2026-12-31). If the app has scrolled, the row is somewhere else.
    ///
    /// An app that holds the offset puts the row back after every scroll of the views, so only the first moves
    /// after `reloadData` count. Every view passes the report on, so a report without another move changes
    /// nothing.
    ///
    /// The table view does not give out the cell by its index path during that move. It must not be asked for
    /// the place of the row either, because it would then measure other rows and move them.
    ///
    /// If rows above have taken other heights in the same pass, the table view moves before it lays out the row
    /// (iOS 26.5 and 27.2 simulators, 2027-01-01). Rows have cells then, but none of them is on screen, as after
    /// a long scroll by the app. The views therefore wait until the table view has laid out rows there. They
    /// follow a move to the end in both cases, so they do not wait at the end.
    private func movedAfterReload(_ scrollView: UIScrollView) -> Bool {
        let earlierOffsetWithoutRows = offsetWithoutRows
        offsetWithoutRows = nil
        guard followsEnd, followsOtherContent, let table = scrollView as? UITableView,
            !isTouched(table), !table.isDecelerating
        else {
            return false
        }
        let offset = table.contentOffset.y
        guard offset != offsetAfterReload else {
            return true
        }
        noteReload(of: table)
        guard movesAfterReload < Self.largestMoveCountAfterReload,
            rowsOfReaderAtEnd.contains(where: \.isBeforeReload)
        else {
            return false
        }
        let rows = table.cellsOfRows.compactMap { RowsOnScreen.Row(in: $0, of: table) }
        let rowInPlace = rows.first { row in
            rowsOfReaderAtEnd.contains { $0.isBeforeReload && $0.isInPlace(row, in: table) }
        }
        if let rowInPlace {
            rowsOfReaderAtEnd.append(RowsOnScreen(rows: [rowInPlace], of: table))
            movesAfterReload += 1
            offsetAfterReload = offset
            self.offset = offset
            returnToEnd()
            return true
        }
        let cells = rows.compactMap(\.cell).filter { !$0.isHidden }
        guard !cells.isEmpty, !cells.contains(where: { $0.frame.intersects(table.bounds) }),
            offset < Self.end(of: table, growth: 0) - 1
        else {
            return false
        }
        offsetWithoutRows = offset
        if offset != earlierOffsetWithoutRows {
            returnToPlace()
        }
        return true
    }

    /// Notes the rows on screen of a collection view or a table view whose reader follows the end.
    ///
    /// After `reloadData`, no cell can have an index path until the end of the layout pass. The earlier note
    /// stays then. The views can also scroll before the first row has a cell, and a table view whose content gets
    /// shorter moves its offset without a report (iOS 27.2 simulator, 2026-12-31). The place therefore takes the
    /// note again after the pass and before each change of the content size.
    private func noteRowsOfReaderAtEnd(of scrollView: UIScrollView) {
        offsetAfterReload = nil
        guard followsEnd, scrollView.isListOrTable else {
            rowsOfReaderAtEnd = []
            return
        }
        guard rowsOfReaderAtEnd.last?.follow(scrollView) != true else {
            return
        }
        guard noteReload(of: scrollView) else {
            return
        }
        let rows = RowsOnScreen(of: scrollView)
        guard !rows.rows.isEmpty else {
            return
        }
        rowsOfReaderAtEnd.removeAll { !$0.isBeforeReload }
        rowsOfReaderAtEnd.append(rows)
    }

    /// Notes that UIKit can put a row on screen back if the row has lost its cell.
    ///
    /// `reloadData` takes the index paths of all cells away, and it can take the cells out of the scroll view
    /// (iOS 26.5 and 27.2 simulators, 2027-01-01). A row that only gets another place in the content keeps its
    /// cell. The note stays until the layout pass of the next frame has ended, or until the scroll view has cells
    /// again. An app that reloads for each piece of a text can do so again in that time, and UIKit then puts back
    /// the row that was there at that moment.
    ///
    /// - Returns: Whether the cells can have index paths now.
    @discardableResult
    private func noteReload(of scrollView: UIScrollView) -> Bool {
        guard let rows = rowsOfReaderAtEnd.last, !rows.isBeforeReload else {
            return true
        }
        let cell = rows.lastCell(in: scrollView)
        guard cell == .lost else {
            return cell == .shown
        }
        rows.isBeforeReload = true
        if scrollView is UITableView {
            movesAfterReload = 0
        }
        NextFrame.main.schedule { [weak self, weak scrollView] in
            NextFrame.main.schedule { [weak self, weak scrollView] in
                guard let self, let scrollView, rowsOfReaderAtEnd.contains(where: { $0 === rows })
                else {
                    return
                }
                rows.isBeforeReload = false
                rowsOfReaderAtEnd.removeAll { $0 === rows }
                noteRowsOfReaderAtEnd(of: scrollView)
                if followsEnd, rowsOfReaderAtEnd.isEmpty {
                    rowsOfReaderAtEnd = [rows]
                }
            }
        }
        return true
    }

    /// Clears ``rowsBeforeEstimates`` after the layout pass of the next frame, because a list can put its
    /// rows back in that pass.
    ///
    /// The pass runs after the display links of its frame, so the rows stay for one frame more. A list that is
    /// past its end has still to come back, so the rows stay until then, but no longer than
    /// ``longestReturnToEnd`` and only in a window.
    private func forgetAfterNextFrame(
        _ rows: RowsOnScreen,
        in list: UICollectionView,
        since start: CFTimeInterval = CACurrentMediaTime()
    ) {
        NextFrame.main.schedule { [weak self, weak list] in
            NextFrame.main.schedule { [weak self, weak list] in
                guard let self, rowsBeforeEstimates === rows else {
                    return
                }
                guard let list, list.window != nil, followsEnd, isPastEnd(of: list),
                    CACurrentMediaTime() - start < Self.longestReturnToEnd
                else {
                    rowsBeforeEstimates = nil
                    return
                }
                forgetAfterNextFrame(rows, in: list, since: start)
            }
        }
    }

    /// Notes the distance if a collection view that takes a new width has moved its offset up to the
    /// end of the content.
    private func noteMoveToEarlyEnd(in scrollView: UIScrollView) {
        guard scrollView is UICollectionView, isAtOtherWidth(than: scrollView), let observedOffset,
            observedOffset > scrollView.contentOffset.y,
            abs(scrollView.contentOffset.y - Self.end(of: scrollView, growth: 0)) < 1
        else {
            return
        }
        distanceMovedToEarlyEnd = observedOffset - scrollView.contentOffset.y
    }

    /// Returns whether a move of the offset undoes the one of ``distanceMovedToEarlyEnd``.
    private func movedBackFromEarlyEnd(by distance: CGFloat) -> Bool {
        guard isSettlingAtNewWidth, distanceMovedToEarlyEnd > 0,
            abs(distance - distanceMovedToEarlyEnd) < 1
        else {
            return false
        }
        distanceMovedToEarlyEnd = 0
        return true
    }

    /// Returns whether a move of the offset is the growth of rows that begin above the reader.
    ///
    /// UIKit counts the rows from the first one on screen down to the offset at which it began its
    /// pass. A view can have moved the offset since, so the move can end at any row above the reader
    /// (iOS 27.2 simulator, 2026-12-27).
    ///
    /// A row that ended above the screen before the pass can have a cell too, and the list need not move for
    /// it. So the rows also count without such rows.
    ///
    /// UIKit can measure a row after one below it as the phone turns, and the list then moves in that order too
    /// (iOS 27.2 simulator, 2027-01-01). So right after a new width, the rows of a move can start anywhere if all
    /// moves of the pass add up to the growth of all rows. If the list does not move for a row and the app
    /// scrolls by just its growth in the same pass, the two look the same.
    private func isGrowth(
        _ distance: CGFloat,
        from offset: CGFloat,
        among resizedRows: [ChangedRow],
        in list: UICollectionView
    ) -> Bool {
        let earlierOffset = movesInPass?.offset ?? offset
        let top = max(offset, earlierOffset) + list.adjustedContentInset.top
        let rows = resizedRows.prefix { $0.earlierTop <= top }
        let rowsOnScreen = rows.drop { $0.earlierBottom <= earlierOffset }
        let distanceMoved = movesInPass?.distance ?? 0
        return [rows, rowsOnScreen].contains { rows in
            let growth = rows.reduce(0) { $0 + $1.growth }
            let isInAnyOrder =
                isSettlingAtNewWidth && abs(growth - distanceMoved - distance) < 1
            return Self.isGrowth(
                distance,
                of: rows,
                after: distanceMoved,
                isInAnyOrder: isInAnyOrder
            )
        }
    }

    /// Returns whether a distance is the growth of neighboring rows that start at the first one, or at the
    /// first one for which the list has not moved in this pass.
    ///
    /// A layout of the app can move the offset once for each row, and a view can scroll back between two of
    /// these moves. A scroll by the app that is only as long as a later row grows still counts, unless
    /// neighboring documents grew by as much.
    ///
    /// The neighboring rows can also start at any other row if `isInAnyOrder` is `true`.
    private static func isGrowth(
        _ distance: CGFloat,
        of rows: ArraySlice<ChangedRow>,
        after distanceMoved: CGFloat,
        isInAnyOrder: Bool
    ) -> Bool {
        var growthBefore: CGFloat = 0
        return rows.indices.contains { first in
            defer { growthBefore += rows[first].growth }
            let isNext = first == rows.startIndex || abs(growthBefore - distanceMoved) < 1
            guard isNext || isInAnyOrder else {
                return false
            }
            var growth: CGFloat = 0
            return rows[first...].contains { row in
                growth += row.growth
                return abs(growth - distance) < 1
            }
        }
    }

    /// Adds a move of the offset to ``movesInPass``, which starts anew once the main actor has finished the
    /// layout pass.
    private func noteMoveInPass(of scrollView: UIScrollView, from offset: CGFloat) {
        guard scrollView.contentOffset.y != offset else {
            return
        }
        if movesInPass == nil {
            movesInPass = MovesInPass(offset: offset, distance: 0)
            Task { [weak self] in
                self?.movesInPass = nil
            }
        }
        movesInPass?.distance += scrollView.contentOffset.y - offset
    }

    /// Returns whether a collection view moved its offset by the growth of rows above the reader, and
    /// puts the text at the reader's place or the end back if so.
    ///
    /// The layout knows the new height of every row. The views know only the documents that they
    /// show, and at a new width a view can already show the document of another row. If the place does
    /// not move with a text yet, it does so from here on, because an offset does not tell how much of
    /// the growth lies above the reader. A ``placeInRow`` tells it by itself.
    ///
    /// The views return to the end in a turn, and otherwise only while they follow other content too. If the
    /// reader has opened a section with a tap, or the rows take their first heights, the list stays where UIKit
    /// leaves it. The reader goes on to follow the end in both cases, because neither of them has scrolled.
    ///
    /// The same holds under a finger and in a fling. UIKit moves the offset for the rows and for the reader one
    /// after the other, also in one frame (iOS 26.5 and 27.2 simulators, 2027-01-01).
    private func movedWithRows(
        _ resizedRows: [ChangedRow],
        by distance: CGFloat,
        in list: UICollectionView
    ) -> Bool {
        guard let observedOffset, viewWithText != nil || placeInRow == nil && !takesNextChange,
            isGrowth(distance, from: observedOffset, among: resizedRows, in: list)
        else {
            return false
        }
        startMovingWithVisibleText(in: list)
        guard viewWithText != nil || followsEnd else {
            return false
        }
        awaitsContentSize = true
        recognizedGrowth += distance
        noteMoveInPass(of: list, from: observedOffset)
        noteMove(from: observedOffset, in: list)
        if let viewWithText {
            viewWithText.returnToScrollAnchor()
            followRowOffScreen(in: list)
        } else if followsOtherContent || isInTurn {
            returnToEnd()
        } else {
            offset += distance
        }
        return true
    }

    /// Returns views that follow each other and whose growth adds up to a distance, or `nil` if there
    /// are none.
    private static func views(
        in views: [MarkdownSurfaceView],
        thatGrewBy distance: CGFloat
    ) -> ArraySlice<MarkdownSurfaceView>? {
        for first in views.indices {
            var growth: CGFloat = 0
            for last in first..<views.endIndex {
                growth += views[last].growthBeforeCell
                if abs(distance - growth) <= 1 {
                    return views[first...last]
                }
            }
        }
        return nil
    }

    /// Whether the latest move of a collection view or a table view came before it could lay out its rows after the
    /// move before it.
    ///
    /// Inside `reconfigureItems` and `reconfigureRows`, UIKit puts the offset back after the views have scrolled, even
    /// if the row keeps its height (iOS 27.2 simulator, 2027-01-02). An app that scrolls back does so after a layout
    /// pass.
    private var movesBeforeLayout = false

    /// Notes ``movesBeforeLayout`` while ``offsetBeforeMove`` is known.
    ///
    /// UIKit changes the offset only on the main actor.
    private var moveObservation: NSKeyValueObservation?

    /// Remembers the offset before a move until the main actor has finished its current work.
    ///
    /// A list that undoes a move does so in the same work (iOS 27.2 simulator, 2026-12-24). The app
    /// can choose that offset at any later time, such as for a jump to the top, and that counts as a
    /// scroll.
    private func noteMove(from offset: CGFloat, in scrollView: UIScrollView) {
        if offsetBeforeMove == nil {
            Task { [weak self, weak scrollView] in
                if let scrollView {
                    self?.noteRowCount(of: scrollView)
                    self?.noteRowsOfReaderAtEnd(of: scrollView)
                }
                self?.offsetBeforeMove = nil
                self?.heightAtUndoneMove = nil
                self?.offsetOfUndoneMove = nil
                self?.rowCountAtUndoneMove = nil
                self?.moveObservation = nil
                self?.movesBeforeLayout = false
            }
        }
        offsetBeforeMove = offset
        guard moveObservation == nil, scrollView.isListOrTable else {
            return
        }
        moveObservation = scrollView.observe(\.contentOffset, options: [.prior]) {
            [weak self] scrollView, change in
            let isPrior = change.isPrior
            MainActor.assumeIsolated {
                if isPrior {
                    self?.movesBeforeLayout = scrollView.layer.needsLayout()
                }
            }
        }
    }

    /// Returns whether a list or a table view has put its offset back to where it was before the last
    /// move, although the reader follows the end and has no finger on it.
    ///
    /// If so, the views scroll to the end again. Both kinds do it while their rows take a new width, for
    /// example when the phone turns back (iOS 27.2 simulator, 2026-12-24).
    ///
    /// A SwiftUI `List` undoes its own move for the new height of a row before the cell takes that
    /// height, and UIKit reports it (iOS 26.5 and 27.2 simulators, 2026-12-26). An app that scrolls
    /// back by the growth of a document does so once the cell has its height, so that counts as a
    /// scroll. A second move back at the same height of the content counts as one too. If the app adds
    /// or removes rows with an animation, UIKit also takes a scroll of the views back once for each
    /// update while it sets the animation up, although the cells have their heights. It can also make
    /// its own move again there after it took it back (iOS 26.5 and 27.2 simulators, 2026-12-30). A list
    /// that holds its offset goes back more often than that, and its offset then stays.
    ///
    /// A table view moves without a report before its content grows, sometimes twice. The views do
    /// not answer the second move at once, because that could go on forever. They scroll again
    /// after the content has grown. Inside `reconfigureRows`, they do not answer the first one at once
    /// either, because UIKit takes the next scroll back as well and then reports it like a scroll by the
    /// app (iOS 27.2 simulator, 2027-01-02).
    ///
    /// UIKit reports the move of a table view that has inserted a row. An app that restores the
    /// offset looks the same, so the move counts only during the layout pass that the views ask
    /// for. Every view passes the report on, so a report without another move changes nothing.
    private func undidMove(_ scrollView: UIScrollView, isReported: Bool) -> Bool {
        let canMoveBack =
            scrollView is UITableView
            ? !isReported || isPerformingLayoutAfterScroll
            : isReported && scrollView is UICollectionView
        guard canMoveBack, followsEnd, !isTouched(scrollView), !scrollView.isDecelerating else {
            return false
        }
        let isAnimatingRows = isAnimatingChangedRows(in: scrollView)
        if isAnimatingRows, scrollView.contentOffset.y == offsetOfUndoneMove {
            offsetOfUndoneMove = nil
            returnToEnd()
            return true
        }
        let rowCount = Self.rowCount(of: scrollView)
        let isForRows = isAnimatingRows && rowCount != rowCountAtUndoneMove
        guard scrollView.contentOffset.y == offsetBeforeMove else {
            return false
        }
        guard
            scrollView is UITableView || hasGrowthBeforeRow || hasChangedRows(in: scrollView)
                || isForRows || movesBeforeLayout
        else {
            return false
        }
        if scrollView.contentSize.height != heightAtUndoneMove || isForRows {
            if isForRows {
                rowCountAtUndoneMove = rowCount
            }
            heightAtUndoneMove = scrollView.contentSize.height
            offsetOfUndoneMove = observedOffset
            if isReported || !movesBeforeLayout {
                returnToEnd()
            }
        } else if isReported {
            return scrollView.contentOffset.y == observedOffset
        }
        if !isReported {
            scrollsAfterContentGrows = true
        }
        return true
    }

    /// Updates the place for a change of a document, before the host gives the views their new
    /// heights.
    ///
    /// While a table view takes a new width, it gives cells to other rows, and their views start
    /// over with the documents of those rows. That is no change to the conversation, so it leaves
    /// the place to ``takeNewWidth(of:)``. A collection view does the same after `reloadData`, until it
    /// has put its rows back, and so does a table view. A reader who follows a growing text at its end goes on
    /// to follow it then.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - startsOver: Whether the document that holds the place starts over, which leaves the
    ///     reader no place in it. The scroll after this change starts from the current offset and
    ///     does not follow the end, and the next change takes the place from the scroll view.
    ///   - hasSelection: Whether the reader has selected text, which ends following the end.
    ///   - document: The document that changed.
    ///   - isUpdate: Whether the document got more text or ended, as ``DocumentLayout/updateCount``
    ///     counts it.
    ///   - replacesText: Whether the document at the reader's place got another text. The cell of another
    ///     row can show another document, which does not count.
    ///   - showsOpenDocument: Whether the view shows a document for the first time that can still get more
    ///     text. In a table view, UIKit can have moved the offset for its row already, so it also counts for a
    ///     reader who was at the end before the row came.
    ///   - replacesDocumentInRow: Whether the view got the document in place of another one while its cell
    ///     showed a row of a collection view.
    func changeDidArrive(
        in scrollView: UIScrollView,
        startsOver: Bool,
        hasSelection: Bool,
        document: DocumentLayout?,
        isUpdate: Bool,
        replacesText: Bool,
        showsOpenDocument: Bool,
        replacesDocumentInRow: Bool
    ) {
        let current = scrollView.contentOffset.y
        followsOtherContent =
            followsOtherContent || isUpdate && wait?.ends(withGrowthOf: document) ?? true
            || replacesText && followsEnd && scrollView.isListOrTable
            || showsOpenDocument && scrollView.isListOrTable
                && (staysInPlace(in: scrollView) || followsEnd && replacesDocumentInRow
                    || pendingLayout != nil)
        if followsOtherContent {
            followsEnd = followsEnd || wait?.endsOnlyWithLaterDocument == true
            wait = nil
        }
        if isSettlingAtNewWidth || isAtOtherWidth(than: scrollView) {
            takeUnobservedScroll(in: scrollView)
        } else if startsOver, replacesText || rowsBeforeEstimates == nil,
            !followsTextAfterReload(of: scrollView)
        {
            offset = current
            followsEnd = false
            pendingLayout = nil
            anchorBeforeMove = nil
            takesNextChange = true
        } else if takesNextChange {
            take(from: scrollView)
            followsEnd = followsEnd || !takesNextChange && isPastEnd(of: scrollView)
        } else if isUpdate, !followsEnd, Self.showsWholeContent(scrollView),
            !awaitsHeights(in: scrollView)
        {
            take(from: scrollView)
        } else {
            takeUnobservedScroll(in: scrollView)
        }
        followsEnd = followsEnd && !hasSelection
        observedOffset = current
        if leavesEndToHost, followsEnd {
            noteEnd(of: scrollView)
        }
    }

    /// Returns whether the reader goes on to follow a document that has grown at the end of a collection view or
    /// a table view although a cell shows another one.
    ///
    /// After `reloadData`, a cell shows another document because it shows another row. A cell with a text instead
    /// of a document replaces the text of its own document then. Neither is a change to the conversation.
    private func followsTextAfterReload(of scrollView: UIScrollView) -> Bool {
        guard followsEnd, followsOtherContent, scrollView.isListOrTable else {
            return false
        }
        noteReload(of: scrollView)
        return rowsOfReaderAtEnd.contains { $0.isBeforeReload }
    }

    /// Raises ``lastEnd`` to an offset at the end where the host has left the scroll view for a tenth of a
    /// second.
    private func noteEnd(of scrollView: UIScrollView) {
        let end = Self.end(of: scrollView, growth: 0)
        let current = min(scrollView.contentOffset.y, end)
        guard current >= end - 1 else {
            earlierEnd = nil
            return
        }
        let now = CACurrentMediaTime()
        if let earlierEnd {
            guard now - earlierEnd.time > 0.1 else {
                return
            }
            lastEnd = max(lastEnd, min(earlierEnd.offset, current))
        }
        earlierEnd = (current, now)
    }

    /// Returns whether the Markdown views set the offset of the scroll view after their changes.
    ///
    /// A table view moves its own offset as the estimated heights of its rows become exact, so the
    /// views move it only for a reader who follows the end and has no finger on it, and for a reader
    /// above the end until a turn is over. If the host scrolls to the end, the reader who follows it is
    /// the one for whom the views do not move a scroll view.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - hasSelection: Whether the reader has selected text, which ends following the end.
    /// - Returns: `true` for every scroll view that is not a table view, unless the host moves it.
    func movesOffset(of scrollView: UIScrollView, hasSelection: Bool) -> Bool {
        let movesToEnd =
            followsEnd && !hasSelection && !isTouched(scrollView)
            && !staysInPlace(in: scrollView)
        guard !(scrollView is UITableView) else {
            return movesToEnd || keepsPlaceInTurn(of: scrollView)
        }
        return !(leavesEndToHost && movesToEnd) || keepsEndAtNewWidth
    }

    /// Returns the content offset that the Markdown views scroll to after their changes.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - shift: The distance that the changes moved the text at the anchor.
    ///   - growth: The points by which the content will have grown when the view scrolls.
    ///   - hasSelection: Whether the reader has selected text, which ends following the end.
    /// - Returns: The end of the content if the reader follows the end and has no finger on the
    ///   scroll view, or as far past it as the offset is while UIKit bounces it back. Otherwise the
    ///   place moved by `shift`, which stops at the top and at the end of the content and where the
    ///   row with the text of the place would leave the screen. It stops nowhere if the reader drags
    ///   the scroll view or it decelerates. Only in a turn, the scroll view then goes no farther past the end
    ///   than it already is or than the reader pulled it.
    func target(
        in scrollView: UIScrollView,
        shift: CGFloat,
        growth: CGFloat,
        hasSelection: Bool
    ) -> CGFloat {
        let end = Self.end(of: scrollView, growth: growth)
        let largestBounce = isInTurn ? distancePastEnd : .infinity
        if returnsToEnd(of: scrollView, hasSelection: hasSelection) {
            let bounce = min(largestBounce, max(0, offset - lastEnd))
            return scrollView.isDecelerating ? end + bounce : end
        }
        if scrollView.isTracking || scrollView.isDecelerating {
            return min(offset + shift, max(scrollView.contentOffset.y, end + largestBounce))
        }
        let offset = offsetWithRowOnScreen(in: scrollView, closestTo: offset + shift)
        return max(-scrollView.adjustedContentInset.top, min(offset, end))
    }

    /// Returns whether the content and the row with the text of the place are tall enough to show the place
    /// at the top after it moved by a distance.
    func reachesPlace(in scrollView: UIScrollView, shift: CGFloat) -> Bool {
        let place = offset + shift
        return place <= Self.end(of: scrollView, growth: 0)
            && offsetWithRowOnScreen(in: scrollView, closestTo: place) == place
    }

    /// Returns the content offset closest to another one at which the row with the text of the place is
    /// on screen, or every row on screen that still has to grow if the place is only an offset.
    ///
    /// For a place in the space of a row, only that row counts, and only if it holds documents. A finger can
    /// move the place out of the row.
    ///
    /// A cell that has not taken its new height yet centers the taller view, so the text can be
    /// outside the row. If the views scrolled there, the list would hide the cell. The cell
    /// would then never take its height, and the views would scroll after it again and again. The rows
    /// below it would move up by the growth. Rows above a cell can also push its row below the screen as they
    /// grow. Such a row does not count, because the collection view would otherwise scroll down to it.
    private func offsetWithRowOnScreen(
        in scrollView: UIScrollView,
        closestTo offset: CGFloat
    ) -> CGFloat {
        guard scrollView is UICollectionView || keepsPlaceInTurn(of: scrollView) else {
            return offset
        }
        if let placeInRow {
            guard placeInRow.hasDocuments, placeInRow.distanceFromTop == 0,
                let row = scrollView.frameOfRow(at: placeInRow.indexPath)
            else {
                return offset
            }
            return max(row.minY - scrollView.bounds.height + 1, min(offset, row.maxY - 1))
        }
        let movedViews =
            viewWithText.map { [$0] } ?? views.allObjects.filter { $0.growthBeforeCell != 0 }
        var closest = offset
        for view in movedViews {
            guard let cell = view.enclosingCell,
                let indexPath = scrollView.indexPathOfRow(in: cell),
                let row = scrollView.frameOfRow(at: indexPath),
                view === viewWithText
                    || cell.frame.intersects(scrollView.bounds)
                        && row.intersects(scrollView.bounds)
            else {
                continue
            }
            closest = max(row.minY - scrollView.bounds.height + 1, min(closest, row.maxY - 1))
        }
        return closest
    }

    /// Returns whether the next scroll of the views goes to the end of the content.
    ///
    /// A reader who follows the end can be above it, because the content grew under their finger. The
    /// place then moves with the text until the scroll view is at rest.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - hasSelection: Whether the reader has selected text, which ends following the end.
    /// - Returns: `false` while a finger is on the scroll view.
    func returnsToEnd(of scrollView: UIScrollView, hasSelection: Bool) -> Bool {
        followsEnd && !hasSelection && !isTouched(scrollView)
            && !(scrollView.isDecelerating && isAboveEndAfterTouch)
            && !staysInPlace(in: scrollView)
    }

    /// Returns whether the reader stays where they are instead of going to the end, as ``wait`` describes.
    ///
    /// A row whose document was complete before it was shown is like any other content that the app adds.
    /// It takes the reader along only if a document has grown since they last touched the scroll view, or if
    /// the document at their place at the end got another text.
    private func staysInPlace(in scrollView: UIScrollView) -> Bool {
        wait != nil || followsEnd && hasNewRowsBelowText(in: scrollView)
    }

    /// Returns whether the app has added rows below the text that the reader saw at the end, while the row of
    /// that text stayed where it was on screen and no document has grown.
    ///
    /// A table view that estimates the rows above again moves its cells first and its offset later in the same
    /// layout pass (iOS 27.2 simulator, 2027-01-01). Nobody has scrolled while the offset is still the one of the
    /// place.
    private func hasNewRowsBelowText(in scrollView: UIScrollView) -> Bool {
        guard !followsOtherContent, !leavesEndToHost, let rowsAtEnd, let view = rowsAtEnd.view,
            view.layout === rowsAtEnd.document,
            scrollView.numberOfRows > rowsAtEnd.count
        else {
            return false
        }
        let distance = Self.distanceFromTop(ofRowWith: view, in: scrollView)
        return abs(distance - rowsAtEnd.distanceFromTop) < 1
            || scrollView is UITableView && scrollView.contentOffset.y == offset
    }

    /// Returns whether a table view has moved its offset for rows that the app added below the reader, and
    /// keeps the place at their text then.
    ///
    /// A table view estimates all its rows again for a new one. The offset changes with the heights of the
    /// rows above, and the text stays where it is on screen.
    ///
    /// Once the app is idle, the table view also measures the rows above the screen. For each of them, it first
    /// changes the size of the content, then the offset by the same height, and then it moves the rows. An app
    /// can scroll by that height too, but then it gets to the end.
    ///
    /// If such a row is shorter than its estimate, the offset is past the end for a moment, and UIKit starts an
    /// animated scroll back. That scroll would go on by the same height once more, so it ends here (iOS 26.5 and
    /// 27.2 simulators, 2027-01-02). UIKit can also go back to the end at once and report that, and then move by the
    /// same height (iOS 26.5 simulator, 2027-01-02). So the move counts from the offset that it reported last.
    private func movedForNewRows(_ scrollView: UIScrollView) -> Bool {
        let movesWithContent =
            latestGrowthInTurn != 0
            && abs(scrollView.contentOffset.y - (observedOffset ?? offset) - latestGrowthInTurn) < 1
            && scrollView.contentOffset.y < Self.end(of: scrollView, growth: 0) - 1
        guard scrollView is UITableView, followsEnd, !isTouched(scrollView),
            !scrollView.isDecelerating, movesWithContent || hasNewRowsBelowText(in: scrollView)
        else {
            return false
        }
        offset = scrollView.contentOffset.y
        wait = wait ?? Wait(views: views)
        endAnimationOfUIKit(in: scrollView)
        return true
    }

    /// Ends following the end if the reader stayed above new rows, because a new width keeps the text on
    /// screen in place for them.
    ///
    /// No view has scrolled since if all new rows are below the screen, so the place can still have to find
    /// them here.
    private func leaveEndAboveNewRows(in scrollView: UIScrollView) {
        followsEnd = followsEnd && !staysInPlace(in: scrollView)
        wait = nil
    }

    /// Returns the distance from the content offset down to the top of the row with a Markdown view.
    ///
    /// The view itself can move inside its row, because a cell centers it until the row has its height.
    private static func distanceFromTop(
        ofRowWith view: MarkdownSurfaceView,
        in scrollView: UIScrollView
    ) -> CGFloat {
        (view.enclosingCell ?? view).convert(CGPoint.zero, to: scrollView).y
            - scrollView.contentOffset.y
    }

    /// Returns how far the place moved by `shift` lies below ``target(in:shift:growth:hasSelection:)``,
    /// or 0 if the place is not on screen below it.
    ///
    /// The distance is more than 0 only while the end of shorter content keeps the offset above
    /// the place.
    func distanceBelowTarget(
        in scrollView: UIScrollView,
        shift: CGFloat,
        growth: CGFloat,
        hasSelection: Bool
    ) -> CGFloat {
        guard !takesNextChange, !followsEnd || hasSelection else {
            return 0
        }
        let target = target(
            in: scrollView,
            shift: shift,
            growth: growth,
            hasSelection: hasSelection
        )
        let distance = offset + shift - target
        return distance > 0 && distance < scrollView.bounds.height ? distance : 0
    }

    /// Scrolls the scroll view after the changes of a Markdown view and moves the place with it.
    ///
    /// If ``movesOffset(of:hasSelection:)`` returns `false`, the place only takes the current offset.
    /// Otherwise the bounce ends if the scroll view has already moved to its new end by itself.
    ///
    /// UIKit rounds every offset to a pixel, so the method leaves an offset that is within half a pixel
    /// of its target. It allows a thousandth of a pixel more for the rounding error of the comparison.
    ///
    /// The method does not scroll a table view that has yet to lay out rows after `reloadData`, because only these
    /// rows tell whether the app has scrolled.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - shift: The distance that the changes moved the text at the anchor.
    ///   - hasSelection: Whether the reader has selected text, which ends following the end.
    func scroll(_ scrollView: UIScrollView, by shift: CGFloat, hasSelection: Bool) {
        returnToEndTime = nil
        takeUnobservedScroll(in: scrollView)
        followsEnd = followsEnd && !hasSelection
        guard offsetWithoutRows != scrollView.contentOffset.y else {
            return
        }
        guard movesOffset(of: scrollView, hasSelection: hasSelection) else {
            offset = scrollView.contentOffset.y
            return
        }
        guard !returnToPlaceInRow(of: scrollView) else {
            return
        }
        if movedToEndInBounce, scrollView.isDecelerating {
            scrollView.stopScrollingAndZooming()
        }
        movedToEndInBounce = false
        wait = staysInPlace(in: scrollView) ? wait ?? Wait(views: views) : nil
        let target = target(in: scrollView, shift: shift, growth: 0, hasSelection: hasSelection)
        if isTouched(scrollView) || isAboveEndAfterTouch && scrollView.isDecelerating {
            offset += shift
            lastEnd += shift
            largestOffsetOfReader += shift
        } else {
            if followsEnd, wait == nil {
                offset = target
                viewWithText = nil
            } else {
                offset += shift
            }
            lastEnd = Self.end(of: scrollView, growth: 0)
            isAboveEndAfterTouch = false
        }
        isScrolling = true
        defer {
            isScrolling = false
            noteRowsOfReaderAtEnd(of: scrollView)
            if followsEnd, !followsOtherContent, wait == nil {
                rowsAtEnd = noteRowsAtEnd(of: scrollView, count: scrollView.numberOfRows)
            }
        }
        endReturnOfUIKit(in: scrollView, before: target)
        let scale = max(1, scrollView.traitCollection.displayScale)
        guard abs(scrollView.contentOffset.y - target) * scale > 0.501,
            !followsEnd || !scrollView.isScrollAnimating || isAnimationOfUIKit == true
        else {
            return
        }
        noteMove(from: scrollView.contentOffset.y, in: scrollView)
        scrollView.contentOffset.y = target
        if let table = scrollView as? UITableView {
            pendingLayout?.firstCells.append(FirstCell(of: table))
        }
    }

    /// Stops UIKit's scroll back to the end or to the top before the views scroll to a target.
    ///
    /// If the target is above the end, only a scroll that a turn has just started ends. An animated scroll of
    /// the app can have taken the place of any other. Under a finger, no scroll ends.
    private func endReturnOfUIKit(in scrollView: UIScrollView, before target: CGFloat) {
        noteAnimation(of: scrollView)
        let hasJustStarted = isInTurn && isNewReturnOfUIKit == true
        let isAtEnd = target >= Self.end(of: scrollView, growth: 0)
        if !isTouched(scrollView), hasJustStarted || isAtEnd {
            endReturnOfUIKit(in: scrollView)
        }
    }

    /// Stops the animation with which UIKit returns a list or a table view to its end or to its top, because
    /// UIKit adds the rest of it to every other move.
    private func endReturnOfUIKit(in scrollView: UIScrollView) {
        noteAnimation(of: scrollView)
        if scrollView.isListOrTable, isAnimationOfUIKit == true {
            scrollView.stopScrollingAndZooming()
            isAnimationOfUIKit = nil
            isNewReturnOfUIKit = nil
            returnOfUIKit = nil
        }
    }

    /// Notes the line of text that a turn kept before the place leaves it for an offset.
    private func noteLineInTurn() {
        if let viewWithText, isTextFromNewWidth, let anchor = viewWithText.layout?.anchor {
            lineInTurn = LineInTurn(view: viewWithText, distance: max(0, -anchor))
        }
    }

    /// Returns whether the line of text that a turn kept is at the same distance below a height of the content.
    ///
    /// The rows above can have taken other heights since then, so only the distance to the document tells that.
    private func showsLineInTurn(below height: CGFloat, in scrollView: UIScrollView) -> Bool {
        guard let lineInTurn,
            let distance = lineInTurn.view?.distanceOfText(below: height, in: scrollView)
        else {
            return false
        }
        return abs(distance - lineInTurn.distance) < 1
    }

    /// Takes the place from the scroll view, and follows the end if the scroll view is there or the
    /// reader pulls it past the end.
    ///
    /// The content can grow under a finger or during a bounce, so a reader who followed the end can
    /// be above it without having moved. They leave the end once the scroll view moves above the
    /// last end that they were at. A reader who was above the end when the finger lifted also
    /// leaves it once the scroll view decelerates upward.
    ///
    /// If the host scrolls to the end, it can be on its way there for many frames. A reader then
    /// leaves the end with any scroll up, and the host with one to above the last end.
    ///
    /// All checks allow for a point, because UIKit rounds the offset to whole pixels.
    private func take(from scrollView: UIScrollView) {
        isWaitingForHeights = takesNextChange && awaitsHeights(in: scrollView)
        guard !isWaitingForHeights else {
            offset = scrollView.contentOffset.y
            takePlaceAtNextFrame(in: scrollView)
            return
        }
        let staysInPlace = staysInPlace(in: scrollView)
        noteLineInTurn()
        offset = scrollView.contentOffset.y
        noteRowCount(of: scrollView)
        placeInRow = nil
        let end = Self.end(of: scrollView, growth: 0)
        distancePastEnd = max(0, offset - end)
        let isMovedByReader = isTouched(scrollView) || scrollView.isDecelerating
        if !isMovedByReader || !scrollView.startsWidthAnimation {
            viewAtEarlierWidth = nil
        }
        largestOffsetOfReader = max(largestOffsetOfReader, offset)
        if offset >= end - 1, isMovedByReader || offset <= end + 1 {
            followsEnd = !Self.isTableViewAtTop(scrollView)
            lastEnd = end
            isAboveEndAfterTouch = false
        } else if isAboveEndAfterTouch {
            followsEnd =
                followsEnd && scrollView.isDecelerating && offset >= observedOffset ?? offset
        } else if leavesEndToHost {
            followsEnd =
                followsEnd && offset >= (isMovedByReader ? largestOffsetOfReader : lastEnd) - 1
        } else {
            followsEnd = followsEnd && isMovedByReader && offset >= lastEnd - 1
        }
        followsEnd = followsEnd && !(staysInPlace && offset < end - 1)
        wait =
            followsEnd && !followsOtherContent && Self.showsWholeContent(scrollView)
            ? Wait(views: views) : nil
        noteOpening(of: scrollView)
        if followsEnd {
            rowsAtEnd = noteRowsAtEnd(of: scrollView, count: scrollView.numberOfRows)
        } else if rowsAtEnd?.count != scrollView.numberOfRows {
            rowsAtEnd = nil
        }
        isScrollToEndUnfinished = false
        takesNextChange = false
        moveToNewEnd = nil
        viewWithText = nil
        anchorBeforeMove = nil
        offsetBeforeMove = nil
        noteRowsOfReaderAtEnd(of: scrollView)
        noteSize(of: scrollView)
    }

    /// Returns whether the content only seems to fit on the screen, because a document there does not have
    /// its height yet.
    ///
    /// A list first estimates its rows, and a stack gives its views a width before they can have a height. The
    /// content takes its new height only after the views have theirs. Its top is its end too until then, but the
    /// reader has not chosen it. A new place therefore waits for the heights, and it also waits in a scroll view
    /// without a size. A table view at its top never counts as being at its end, so it does not wait.
    private func awaitsHeights(in scrollView: UIScrollView) -> Bool {
        guard !scrollView.bounds.isEmpty else {
            return true
        }
        guard !(scrollView is UITableView), Self.showsWholeContent(scrollView) else {
            return false
        }
        let height = scrollView.contentSize.height + 1
        let shown = views.allObjects.filter { !$0.isInHiddenView }
        return shown.isEmpty
            || !shown.allSatisfy { view in
                view.hasTakenHeight && view.convert(view.bounds, to: scrollView).maxY <= height
            }
    }

    /// Takes a place that waits for the heights of the documents at the next frame, if they have them then.
    ///
    /// No change of a document has to come after the last height. Without this, a row that the app adds later
    /// could push the end off the screen before the reader counts as at the end.
    private func takePlaceAtNextFrame(in scrollView: UIScrollView) {
        guard !isPlaceScheduled else {
            return
        }
        isPlaceScheduled = true
        NextFrame.main.schedule { [weak self, weak scrollView] in
            guard let self else {
                return
            }
            isPlaceScheduled = false
            if let scrollView, takesNextChange, !awaitsHeights(in: scrollView) {
                take(from: scrollView)
            }
        }
    }

    /// Returns the rows of a collection view or a table view whose reader is at the end.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - count: The number of rows that the list had when the reader or the app chose that end.
    /// - Returns: The rows, without a view if no text of a document is on screen, or `nil` for any other scroll
    ///   view.
    private func noteRowsAtEnd(of scrollView: UIScrollView, count: Int) -> RowsAtEnd? {
        guard scrollView.isListOrTable else {
            return nil
        }
        let view = firstViewWithVisibleText(in: scrollView)
        return RowsAtEnd(
            count: count,
            view: view,
            document: view?.layout,
            distanceFromTop: view.map { Self.distanceFromTop(ofRowWith: $0, in: scrollView) } ?? 0
        )
    }

    /// Notes the rows at the end again if no view had text there, if the view with the first text shows it no
    /// longer, or if the app has removed rows.
    ///
    /// After a scroll to the end, the rows there can have no cells until the next layout pass, and SwiftUI can
    /// give a cell another view for the same document. After a removed row, the first text is lower on the
    /// screen. The place could not tell then that rows which the app adds are below the reader. The views
    /// therefore ask for a new note once Core Animation has laid all of them out.
    ///
    /// The rows can take other heights than their estimates in that pass. If they take less, UIKit scrolls back
    /// to the new end over several frames. If they take more, the reader is above it until the views scroll. The
    /// reader follows the end in both cases, so the note does not depend on the offset.
    ///
    /// Once a document has grown, the reader follows new rows too, and the next touch notes the rows itself. The
    /// views therefore do not count the rows while a text streams.
    func noteRowsAtEndAgain(of scrollView: UIScrollView) {
        guard followsEnd, !followsOtherContent, let rowsAtEnd else {
            return
        }
        let count = scrollView.numberOfRows
        let hasLostText = rowsAtEnd.view.map { $0.layout !== rowsAtEnd.document } ?? true
        guard count < rowsAtEnd.count || count == rowsAtEnd.count && hasLostText else {
            return
        }
        self.rowsAtEnd = noteRowsAtEnd(of: scrollView, count: count)
    }

    /// Notes that UIKit can still finish a scroll by the app, which it does in the next layout pass.
    ///
    /// That pass can run in the next frame, after its display links, so the note ends a frame later.
    private func waitForEndOfScroll() {
        isScrollToEndUnfinished = true
        scrollToEndCount += 1
        let count = scrollToEndCount
        NextFrame.main.schedule { [weak self] in
            NextFrame.main.schedule { [weak self] in
                guard let self, scrollToEndCount == count else {
                    return
                }
                isScrollToEndUnfinished = false
            }
        }
    }

    /// Takes the place from the scroll view if its offset moved without a notification, as it
    /// does when the app sets the bounds of the scroll view.
    ///
    /// A table view in a turn also takes back the scrolls that the views made in its layout pass, exactly to
    /// the offset before the first of them, and without a notification (iOS 26.5 and 27.2 simulators,
    /// 2026-12-31). That does not count as a scroll.
    ///
    /// In `reconfigureRows`, a table view also moves past its end for a row that gets taller, before its content
    /// does (iOS 26.5 simulator, 2027-01-02). A reader who follows the end still does then.
    ///
    /// Before the place has seen the scroll view, it only notes the offset, because the first
    /// change of a document sets the place.
    func takeUnobservedScroll(in scrollView: UIScrollView) {
        guard
            offsetWithoutRows != scrollView.contentOffset.y || isAtOtherWidth(than: scrollView)
        else {
            if !movedAfterReload(scrollView) {
                take(from: scrollView)
            }
            return
        }
        offsetWithoutRows = nil
        if let observedOffset, scrollView.contentOffset.y != observedOffset,
            !isAtOtherWidth(than: scrollView), !movedInTurnOfStack(scrollView),
            !offsetsBeforeScrolls.contains(scrollView.contentOffset.y)
                || !movedInTurnOfTable(scrollView),
            !undidMove(scrollView, isReported: false), !movedForNewRows(scrollView),
            !movedWithEstimates(scrollView), !movedAfterReload(scrollView),
            !(followsEnd && scrollView is UITableView && isPastEnd(of: scrollView))
        {
            take(from: scrollView)
        }
        observedOffset = scrollView.contentOffset.y
    }

    /// Returns the largest content offset at which the scroll view rests once its content has
    /// grown by `growth` points.
    private static func end(of scrollView: UIScrollView, growth: CGFloat) -> CGFloat {
        let insets = scrollView.adjustedContentInset
        return max(
            -insets.top,
            scrollView.contentSize.height + growth + insets.bottom - scrollView.bounds.height
        )
    }
}
