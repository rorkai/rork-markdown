import SwiftUI
import Testing
import UIKit

@testable import RorkMarkdown

/// The tests that turn a collection view whose reader is in a row without a Markdown view.
///
/// They run one at a time, because all views of the process share the time for first layouts.
@Suite(.serialized)
@MainActor
struct PlaceInRowTests {
    @Test(
        "The same part of a long message without Markdown is at the top after a turn",
        arguments: [0.1, 0.5, 0.9],
        [false, true]
    )
    func partOfALongMessageStaysAtTheTop(part: CGFloat, isAnimated: Bool) async throws {
        let list = try await ListOfMessages(barHeight: 60)
        await list.scroll(toPart: part)
        await list.turn(isAnimated: isAnimated)
        let partAtTop = try #require(list.partAtTop)
        #expect(abs(partAtTop - part) < 0.002)
    }

    /// The documents are short, because in the test runner a collection view measures its cells again only
    /// twice.
    @Test("A reader in a long message is back at the same part after some turns")
    func partOfALongMessageStaysAtTheTopInSomeTurns() async throws {
        let list = try await ListOfMessages(paragraphs: 1)
        await list.scroll(toPart: 0.4)
        for _ in 0..<4 {
            await list.turn(isAnimated: true)
            let partAtTop = try #require(list.partAtTop)
            #expect(abs(partAtTop - 0.4) < 0.002)
        }
    }

    /// In the turn back, UIKit first moves the offset up to the end of the content.
    @Test("A reader in a message at the end of a list is back at the same part after some turns")
    func partOfAMessageAtTheEndStaysAtTheTopInSomeTurns() async throws {
        let list = try await ListOfMessages(paragraphs: 1)
        for row in (ListOfMessages.row + 1)..<ListOfMessages.rowCount {
            list.removeRow(row)
        }
        await list.settle()
        await list.scroll(toPart: 0.6)
        for _ in 0..<4 {
            await list.turn(isAnimated: false)
            let partAtTop = try #require(list.partAtTop)
            #expect(abs(partAtTop - 0.6) < 0.002)
        }
    }

    /// A keyboard can go away right before the turn.
    ///
    /// UIKit then moves the offset up to the new end, but the reader did not go there.
    @Test(
        "A part of a message near the end stays at the top if the list got taller before the turn"
    )
    func partOfAMessageStaysAtTheTopIfTheListGotTallerBefore() async throws {
        let list = try await ListOfMessages(paragraphs: 1)
        for row in (ListOfMessages.row + 1)..<ListOfMessages.rowCount {
            list.removeRow(row)
        }
        list.view.frame.size.height = 300
        await list.settle()
        list.view.contentOffset.y = list.end - 200
        await list.settle()
        let part = try #require(list.partAtTop)
        list.view.frame.size.height = 640
        list.layout()
        try #require(abs(list.view.contentOffset.y - list.end) < 1)
        await list.turn(isAnimated: true) { $0.view.frame.size.height = 200 }
        #expect(abs(try #require(list.partAtTop) - part) < 0.002)
    }

    @Test("A reader at the end stays in place if a message below the documents grows in a turn")
    func readerAtTheEndStaysIfAMessageGrowsInATurn() async throws {
        let list = try await ListOfMessages(paragraphs: 1)
        for row in (ListOfMessages.row + 1)..<ListOfMessages.rowCount {
            list.removeRow(row)
        }
        await list.settle()
        list.view.contentOffset.y = list.end
        await list.settle()
        await list.startTurn()
        await list.settle()
        let place = list.view.contentOffset.y
        let end = list.end
        list.change { $0.message += "\n" + ListOfMessages.message(paragraphs: 2) }
        await list.settle()
        try #require(list.end > end + 20)
        #expect(abs(list.view.contentOffset.y - place) < 1)
        list.view.contentInset.bottom += 20
        await list.settle()
        #expect(abs(list.view.contentOffset.y - place) < 1)
    }

    @Test("A message without Markdown that starts below the top is as far below it after a turn")
    func messageStaysAtItsDistanceFromTheTop() async throws {
        let list = try await ListOfMessages()
        await list.scroll(toPart: 0)
        list.view.contentOffset.y -= 8
        await list.settle()
        let distance = try #require(list.distanceFromTop)
        try #require(abs(distance - 8) < 1)
        await list.turn(isAnimated: false)
        let newDistance = try #require(list.distanceFromTop)
        #expect(abs(newDistance - distance) < 1)
    }

    @Test("A message that also gets shorter in a turn shows the same part of its new height")
    func messageThatChangesInATurnShowsTheSamePart() async throws {
        let list = try await ListOfMessages()
        await list.scroll(toPart: 0.5)
        await list.turn(isAnimated: false) { $0.message = ListOfMessages.message(paragraphs: 5) }
        let part = try #require(list.partAtTop)
        #expect(abs(part - 0.5) < 0.002)
    }

    @Test(
        "A message stays at its part if the app removes another row in a turn",
        arguments: [0, 6]
    )
    func messageBesideARemovedRowStays(row: Int) async throws {
        let list = try await ListOfMessages()
        await list.scroll(toPart: 0.5)
        await list.turn(isAnimated: false) { $0.removeRow(row) }
        let part = try #require(list.partAtTop)
        #expect(abs(part - 0.5) < 0.002)
    }

    @Test("A list whose message goes away in a turn shows the rows around it")
    func messageThatGoesAwayInATurnLeavesTheRowsAroundIt() async throws {
        let list = try await ListOfMessages()
        await list.scroll(toPart: 0.5)
        await list.turn(isAnimated: false) { $0.removeRow(ListOfMessages.row) }
        #expect(!list.visibleRows.isEmpty)
        #expect(list.visibleRows.isSubset(of: [2, 4]))
        let offset = list.view.contentOffset.y
        await list.settle()
        #expect(list.view.contentOffset.y == offset)
    }

    @Test("A list that the app scrolls after a turn keeps the new part at the next turn")
    func scrollOfTheAppAfterATurnSetsAnotherPart() async throws {
        let list = try await ListOfMessages(paragraphs: 1)
        await list.scroll(toPart: 0.5)
        await list.turn(isAnimated: false)
        await list.scroll(toPart: 0.2)
        await list.turn(isAnimated: false)
        let part = try #require(list.partAtTop)
        #expect(abs(part - 0.2) < 0.002)
    }

    @Test("An app can scroll a list in steps of less than a point after a turn")
    func smallStepsOfTheAppAfterATurnCount() async throws {
        let list = try await ListOfMessages(paragraphs: 1)
        await list.scroll(toPart: 0.4)
        await list.turn(isAnimated: false)
        let offset = list.view.contentOffset.y
        let pixel = 1 / list.view.traitCollection.displayScale
        for _ in 0..<30 {
            list.view.contentOffset.y += pixel
            list.layout()
        }
        #expect(abs(list.view.contentOffset.y - offset - 30 * pixel) < 1)
    }

    @Test("A message without Markdown starts a turn at the place that it has after it")
    func messageStartsATurnAtItsPlace() async throws {
        let list = try await ListOfMessages()
        await list.scroll(toPart: 0.5)
        let distance = try #require(await list.distanceAtTheStartOfATurn())
        #expect(abs(distance) < 1)
    }

    /// The reader is in the message, at its end and in a document.
    @Test(
        "The first frame of a turn shows all that a row holds at its new place in the row",
        arguments: [0.5, 0.9, 1.2]
    )
    func contentOfRowsStartsATurnAtItsPlace(part: CGFloat) async throws {
        let list = try await ListOfMessages(paragraphs: 1, hasTables: true)
        await list.scroll(toPart: part)
        list.scrollTablesToEnd()
        for _ in 0..<2 {
            let distance = try #require(await list.distanceOfContentAtTheStartOfATurn())
            #expect(distance < 1)
        }
    }

    @Test("A motion that an app repeats in a row goes on if a turn begins in the same moment")
    func repeatedMotionGoesOnInATurn() async throws {
        let list = try await ListOfMessages()
        await list.scroll(toPart: 0.5)
        let dot = UIView(frame: CGRect(x: 0, y: 20, width: 8, height: 8))
        let motion = CABasicAnimation(keyPath: "position")
        motion.isAdditive = true
        motion.fromValue = CGPoint(x: 0, y: 6)
        motion.toValue = CGPoint.zero
        motion.duration = 1
        motion.repeatDuration = 3_600
        await list.turn(isAnimated: true) { list in
            list.view.visibleCells.first?.addSubview(dot)
            UIView.animate(withDuration: 1, delay: 0, options: [.repeat, .autoreverse]) {
                dot.center.y -= 6
            }
            dot.layer.add(motion, forKey: "motion")
        }
        #expect(dot.layer.additiveAnimations(of: "position").count == 2)
    }
}

/// A collection view with a long message without Markdown between documents that have a line of text
/// below them.
@MainActor
private final class ListOfMessages {
    private static var count = 0
    static let row = 3
    static let rowCount = 7

    /// The margin at both sides of each row.
    private static let sideMargin: CGFloat = 16

    let view: UICollectionView
    var message = ListOfMessages.message(paragraphs: 9)
    private let window: UIWindow
    private let barHeight: CGFloat
    private let hasTables: Bool

    /// The text of the documents.
    ///
    /// Each one has line breaks at the end that do not show, because only one view takes the layout that is
    /// prepared for a text.
    private let texts: [String]
    private var source: UICollectionViewDiffableDataSource<Int, Int>?

    /// Creates a collection view on screen, in portrait.
    ///
    /// - Parameters:
    ///   - paragraphs: The number of paragraphs in each document.
    ///   - barHeight: The height of the bar that covers its top in portrait.
    ///   - hasTables: Whether a table view that scrolls is below each document.
    /// - Throws: The error of ``makeWindow()``.
    init(paragraphs: Int = 6, barHeight: CGFloat = 0, hasTables: Bool = false) async throws {
        self.barHeight = barHeight
        self.hasTables = hasTables
        Self.count += 1
        let number = Self.count * 10
        texts = (0..<Self.rowCount).map {
            Self.message(paragraphs: paragraphs) + String(repeating: "\n", count: number + $0)
        }
        window = try makeWindow()
        view = UICollectionView(
            frame: CGRect(x: 0, y: 0, width: 320, height: 640),
            collectionViewLayout: UICollectionViewCompositionalLayout.list(
                using: UICollectionLayoutListConfiguration(appearance: .plain)
            )
        )
        view.contentInsetAdjustmentBehavior = .never
        view.contentInset.top = barHeight
        let cells = (0..<Self.rowCount).map { _ in
            UICollectionView.CellRegistration<MessageCell, Int> { [unowned self] cell, _, row in
                cell.contentConfiguration = content(ofRow: row)
            }
        }
        source = UICollectionViewDiffableDataSource(collectionView: view) {
            $0.dequeueConfiguredReusableCell(using: cells[$2], for: $1, item: $2)
        }
        window.isHidden = false
        window.addSubview(view)
        await prepareDocuments()
        var snapshot = NSDiffableDataSourceSnapshot<Int, Int>()
        snapshot.appendSections([0])
        snapshot.appendItems(Array(0..<Self.rowCount))
        await source?.apply(snapshot, animatingDifferences: false)
        await settle()
        await prepareDocuments()
        view.scrollToItem(at: IndexPath(item: Self.row, section: 0), at: .top, animated: false)
        await settle()
    }

    private func content(ofRow row: Int) -> some UIContentConfiguration {
        UIHostingConfiguration {
            Group {
                if row == Self.row {
                    Text(message)
                } else {
                    VStack(alignment: .leading, spacing: 8) {
                        Markdown(texts[row])
                        Text("Read at noon")
                        if hasTables {
                            VisitTable().frame(height: 200)
                        }
                    }
                }
            }
            .font(.body)
            .dynamicTypeSize(.large)
        }
        .margins(.horizontal, Self.sideMargin)
    }

    /// Lays the documents out for portrait, so that each row has its exact height as soon as it appears.
    ///
    /// Without that, a document can get its height after the test has scrolled, and the test would start at
    /// another place.
    private func prepareDocuments() async {
        var environment = EnvironmentValues()
        environment.font = .body
        environment.dynamicTypeSize = .large
        environment.legibilityWeight = .regular
        for text in texts {
            await Markdown.prepareForDisplay(
                text,
                width: view.bounds.width - 2 * Self.sideMargin,
                environment: environment
            )
        }
    }

    static func message(paragraphs: Int) -> String {
        let sentences = String(repeating: "The gauge was clean at the visit. ", count: 9)
        return (0..<paragraphs).map { "Paragraph \($0). " + sentences }.joined(separator: "\n\n")
    }

    /// The largest content offset at which the collection view rests.
    var end: CGFloat {
        view.contentSize.height - view.bounds.height
    }

    private var top: CGFloat {
        view.contentOffset.y + view.contentInset.top
    }

    private var frameOfMessage: CGRect? {
        source?.indexPath(for: Self.row).flatMap(view.layoutAttributesForItem)?.frame
    }

    /// The part of the message's height that lies above the visible area below the bar.
    var partAtTop: CGFloat? {
        frameOfMessage.map { (top - $0.minY) / $0.height }
    }

    /// The distance of the message from the top of the visible area.
    var distanceFromTop: CGFloat? {
        frameOfMessage.map { $0.minY - top }
    }

    /// Scrolls until a part of the message's height is above the visible area.
    func scroll(toPart part: CGFloat) async {
        if let frame = frameOfMessage {
            view.contentOffset.y = frame.minY + part * frame.height - view.contentInset.top
        }
        await settle()
    }

    func scrollTablesToEnd() {
        var views: [UIView] = [view]
        while let view = views.popLast() {
            views += view.subviews
            if let table = view as? UITableView {
                let end = IndexPath(row: VisitTable.rowCount - 1, section: 0)
                table.scrollToRow(at: end, at: .bottom, animated: false)
            }
        }
    }

    /// The rows on screen, by the numbers that they had at first.
    var visibleRows: Set<Int> {
        Set(view.indexPathsForVisibleItems.compactMap { source?.itemIdentifier(for: $0) })
    }

    func layout() {
        window.layoutIfNeeded()
    }

    /// Removes a row from the list, by the number that it had at first.
    func removeRow(_ row: Int) {
        guard var snapshot = source?.snapshot() else {
            return
        }
        snapshot.deleteItems([row])
        source?.apply(snapshot, animatingDifferences: false)
    }

    /// Swaps the width and the height of the collection view and shows or hides the bar, as turning the
    /// phone does, and waits until the documents have their heights.
    ///
    /// - Parameters:
    ///   - isAnimated: Whether UIKit animates the turn.
    ///   - change: Changes the list in the same turn.
    func turn(
        isAnimated: Bool,
        change: @escaping (ListOfMessages) -> Void = { _ in }
    ) async {
        if isAnimated {
            await withCheckedContinuation { continuation in
                UIView.animate(withDuration: 0.1) {
                    self.takeNewSize(change: change)
                } completion: { _ in
                    continuation.resume()
                }
            }
        } else {
            takeNewSize(change: change)
        }
        await settle()
    }

    private func takeNewSize(change: (ListOfMessages) -> Void) {
        view.frame.size = CGSize(width: view.frame.height, height: view.frame.width)
        view.contentInset.top = view.frame.width > view.frame.height ? 0 : barHeight
        self.change(change)
        window.layoutIfNeeded()
    }

    /// Changes the list and shows the message again if its text is another one then.
    func change(_ change: (ListOfMessages) -> Void) {
        let text = message
        change(self)
        if message != text, var snapshot = source?.snapshot() {
            snapshot.reconfigureItems([Self.row])
            source?.apply(snapshot, animatingDifferences: false)
        }
    }

    /// Starts a turn with an animation and returns how far above or below its place after the turn the
    /// message is at first, or `nil` if it is not on screen.
    func distanceAtTheStartOfATurn() async -> CGFloat? {
        await startTurn()
        let cell = view.cellForItem(at: IndexPath(item: Self.row, section: 0))
        guard let message = cell?.layer.presentation(), let list = view.layer.presentation() else {
            return nil
        }
        let start = message.frame.minY - list.bounds.minY
        removeAnimations()
        await settle()
        return frameOfMessage.map { start - ($0.minY - view.bounds.minY) }
    }

    /// Starts a turn with an animation and returns the largest distance between the place where the
    /// first frame shows something in a row and the place that the layout has given it, or `nil` if no
    /// row is on screen.
    func distanceOfContentAtTheStartOfATurn() async -> CGFloat? {
        await startTurn()
        let distance = view.visibleCells.map { distanceOfContent(in: $0.layer) }.max()
        removeAnimations()
        await settle()
        return distance
    }

    func startTurn() async {
        UIView.animate(withDuration: 3_600) {
            self.takeNewSize { _ in }
        }
        CATransaction.flush()
        await mainRunLoopSleeps(times: 1)
    }

    private func distanceOfContent(in layer: CALayer) -> CGFloat {
        guard let shownLayer = layer.presentation(), let shownList = view.layer.presentation()
        else {
            return 0
        }
        let place = layer.convert(layer.bounds, to: view.layer)
        let start = shownLayer.convert(shownLayer.bounds, to: shownList)
        let distance = max(abs(start.minY - place.minY), abs(start.maxY - place.maxY))
        let content = layer.delegate is MarkdownSurfaceView ? [] : layer.sublayers ?? []
        return content.map(distanceOfContent).reduce(distance, max)
    }

    private func removeAnimations() {
        var layers = [view.layer]
        while let layer = layers.popLast() {
            layer.removeAllAnimations()
            layers += layer.sublayers ?? []
        }
    }

    /// Lays the window out until the documents on screen have their layouts and their rows the heights.
    func settle() async {
        for _ in 0..<4 {
            window.layoutIfNeeded()
            for cell in view.visibleCells {
                for surface in surfaces(in: cell) {
                    await surface.layout?.waitForLayout()
                }
            }
            CATransaction.flush()
            await withCheckedContinuation { continuation in
                NextFrame.main.schedule {
                    continuation.resume()
                }
            }
        }
        window.layoutIfNeeded()
    }
}

/// The margins of a cell do not depend on its place under the status bar without the safe area.
private final class MessageCell: UICollectionViewListCell {
    override var safeAreaInsets: UIEdgeInsets { .zero }
}

/// A table view in a row, whose cells take other heights at another width.
private struct VisitTable: UIViewRepresentable {
    static let rowCount = 12

    final class Source: NSObject, UITableViewDataSource {
        func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
            rowCount
        }

        func tableView(
            _ tableView: UITableView,
            cellForRowAt indexPath: IndexPath
        ) -> UITableViewCell {
            let cell = UITableViewCell()
            var content = cell.defaultContentConfiguration()
            content.text = String(repeating: "The gauge was clean at the visit. ", count: 4)
            cell.contentConfiguration = content
            return cell
        }
    }

    func makeCoordinator() -> Source {
        Source()
    }

    func makeUIView(context: Context) -> UITableView {
        let view = UITableView()
        view.dataSource = context.coordinator
        return view
    }

    func updateUIView(_ view: UITableView, context: Context) {}
}
