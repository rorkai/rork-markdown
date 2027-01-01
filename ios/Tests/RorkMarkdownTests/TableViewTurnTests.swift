import SwiftUI
import Testing
import UIKit

@testable import RorkMarkdown

@MainActor
@Test(
    "A reader at the end of a table view stays there when the phone turns and turns back",
    arguments: [2, 3, 4, 5, 40]
)
func readerAtTheEndOfATableViewStaysThereAfterTwoTurns(paragraphs: Int) async throws {
    let table = try await TableOfDocuments(paragraphs: paragraphs)
    for _ in 0..<2 {
        await table.turn()
        #expect(abs(table.view.contentOffset.y - table.end) < 1)
    }
}

@MainActor
@Test(
    "The last row of a table view begins a turn of the phone at the lower edge of the screen",
    arguments: [false, true],
    [8, 40]
)
func lastRowOfATableViewStaysOnScreenDuringATurn(startsWide: Bool, paragraphs: Int) async throws {
    let table = try await TableOfDocuments(paragraphs: paragraphs, isWide: startsWide)
    await table.turn()
    let distance = try #require(table.distanceAtStartOfTurn)
    #expect(abs(distance) <= 44)
}

@MainActor
@Test("A new cell for a long document does not grow from nothing while the phone turns")
func newCellOfATableViewDoesNotGrowDuringATurn() async throws {
    let table = try await TableOfDocuments(paragraphs: 40)
    await table.turn()
    #expect(table.keysOfLastDocumentAtStartOfTurn?.contains("anchorPoint") == false)
}

@MainActor
@Test("A long document in a table view answers a new width with about its height there")
func documentInATableViewEstimatesItsHeightAtANewWidth() async throws {
    let table = try await TableOfDocuments(paragraphs: 40)
    await table.turn()
    let rowHeight = try #require(table.heightOfLastRowAtStartOfTurn)
    let documentHeight = try #require(table.lastDocument?.intrinsicContentSize.height)
    #expect(abs(rowHeight - documentHeight) < documentHeight / 4)
}

@MainActor
@Test("A cell that shows another document while the phone turns keeps the reader at the end")
func cellWithAnotherDocumentKeepsTheReaderAtTheEndOfATableView() async throws {
    let table = try await TableOfDocuments(paragraphs: 40)
    await table.turn {
        table.lastCell?.contentConfiguration = UIHostingConfiguration {
            Markdown(TableOfDocuments.text(3, of: 40))
        }
    }
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

/// The row is still shorter than its document when the table view turns again.
///
/// The test runner has no app, so UIKit measures a cell again only twice (iOS 26.5 and 27.2 simulators,
/// 2026-12-26). In an app, the row has the height of its document a frame later. The document starts above
/// the row until then.
@MainActor
@Test(
    "The first line on screen stays at its place when a table view turns and turns back",
    arguments: [150, 300, 1_500, 3_000],
    [false, true]
)
func firstLineOfATableViewStaysInPlaceInTwoTurns(place: CGFloat, startsWide: Bool) async throws {
    let table = try await TableOfDocuments(paragraphs: 40, isWide: startsWide)
    await table.scroll(toRow: 3, distanceFromTop: place)
    let line = try #require(table.firstLine(inRow: 3))
    let distance = try #require(table.distanceFromTop(of: line)).atEnd
    for _ in 0..<2 {
        table.startTurn()
        #expect(abs(try #require(table.distanceFromTop(of: line)).atStart - distance) < 1)
        await table.endTurn()
        #expect(abs(try #require(table.distanceFromTop(of: line)).atEnd - distance) < 1)
    }
}

@MainActor
@Test(
    "The same part of a long row without a Markdown view is above the screen after a table view turns",
    arguments: [0.3, 0.7]
)
func rowWithoutADocumentStaysInPlaceWhenATableViewTurns(part: CGFloat) async throws {
    let table = try await TableOfDocuments(paragraphs: 40, plainRow: 3)
    let row = IndexPath(row: 3, section: 0)
    await table.scroll(toRow: 3, distanceFromTop: 0)
    await table.scroll(toRow: 3, distanceFromTop: table.view.rectForRow(at: row).height * part)
    for _ in 0..<2 {
        table.startTurn()
        await table.endTurn()
        let frame = table.view.rectForRow(at: row)
        #expect(abs(table.view.contentOffset.y - frame.minY - part * frame.height) < 1)
    }
}

/// The app shows more of a message in the turn, so the row fills the screen.
@MainActor
@Test(
    "A long row stays at its part if the last document leaves a table view during a turn",
    arguments: [false, true]
)
func rowStaysInPlaceAfterTheLastDocumentLeftATableView(comesBack: Bool) async throws {
    let table = try await TableOfDocuments(paragraphs: 40, isWide: true, plainRow: 3)
    let row = IndexPath(row: 3, section: 0)
    let height = table.view.rectForRow(at: row).height
    let part = (height - 390) / height
    await table.scroll(toRow: 3, distanceFromTop: height * part)
    table.startTurn()
    table.removeDocuments()
    await table.changeRowWithoutADocument(paragraphs: 60)
    try #require(table.documents.isEmpty)
    if comesBack {
        await table.changeRowWithoutADocument(paragraphs: 30)
        table.view.reloadRows(at: [4, 5].map { IndexPath(row: $0, section: 0) }, with: .none)
        try #require(!table.documents.isEmpty)
    }
    await table.endTurn()
    let frame = table.view.rectForRow(at: row)
    try #require(frame.height > height + 1_000)
    #expect(abs(table.view.contentOffset.y - frame.minY - part * frame.height) < 1)
}

/// UIKit moves the offset by the height that a bar gains, but it can do so after the rows are at their new
/// places (iOS 27.2 simulator, 2026-12-31).
@MainActor
@Test("The first line on screen stays below a bar that a turn brings to a table view")
func firstLineOfATableViewStaysBelowANewBar() async throws {
    let table = try await TableOfDocuments(paragraphs: 40, isWide: true)
    await table.scroll(toRow: 3, distanceFromTop: 1_500)
    let line = try #require(table.firstLine(inRow: 3))
    let distance = try #require(table.distanceFromTop(of: line)).atEnd
    table.startTurn {
        table.view.contentInset.top = 62
        table.view.layoutIfNeeded()
        table.view.contentOffset.y -= 62
    }
    await table.endTurn()
    #expect(abs(try #require(table.distanceFromTop(of: line)).atEnd - distance - 62) < 1)
}

@MainActor
@Test("A table view stays where the app scrolls it in a turn", arguments: [false, true])
func tableViewStaysWhereTheAppScrollsItInATurn(setsBounds: Bool) async throws {
    let table = try await TableOfDocuments(paragraphs: 40)
    await table.scroll(toRow: 3, distanceFromTop: 1_500)
    table.startTurn()
    let row = IndexPath(row: 1, section: 0)
    if setsBounds {
        table.view.bounds.origin.y = table.view.rectForRow(at: row).minY
    } else {
        table.view.scrollToRow(at: row, at: .top, animated: false)
    }
    await table.endTurn()
    #expect(abs(table.view.contentOffset.y - table.view.rectForRow(at: row).minY) < 1)
}

@MainActor
@Test("A turn of the phone leaves the animated offset alone if all rows fit after it")
func tableViewWithoutAnythingToScrollKeepsUIKitsAnimation() async throws {
    let table = try await TableOfDocuments(rows: 6, paragraphs: 1, isWide: true)
    try #require(table.end > 0)
    await table.turn()
    try #require(table.end < 0)
    let keys = try #require(table.keysAtStartOfTurn)
    #expect(!keys.contains { $0.contains("row") })
}

@MainActor
@Test("A turn of the phone leaves the animated offset alone if all rows fit before it")
func tableViewWithoutAnythingToScrollBeforeKeepsUIKitsAnimation() async throws {
    let table = try await TableOfDocuments(rows: 8, paragraphs: 1)
    await table.removeLastRows(2)
    try #require(table.end < 0)
    await table.turn()
    try #require(table.end > 0)
    let keys = try #require(table.keysAtStartOfTurn)
    #expect(!keys.contains { $0.contains("row") })
}

@MainActor
@Test("The offset follows the last row when the content gets shorter than the screen was before")
func offsetFollowsTheLastRowWhenTheContentGetsShorterThanTheScreenWas() throws {
    let source = OneRow()
    let table = tableViewInATurn(with: source, distanceOfOffset: 528)
    table.animateOffsetWithLastRow(fromInset: 0)
    #expect(table.layer.startOfAnimations(of: "bounds.origin", \.cgPointValue.y) == -472)
    let cell = try #require(table.visibleCells.first)
    cell.layer.addAdditiveAnimation(
        of: "position",
        from: NSValue(cgPoint: CGPoint(x: 0, y: -100))
    )
    table.animateOffsetWithLastRow(fromInset: 0)
    #expect(table.layer.startOfAnimations(of: "bounds.origin", \.cgPointValue.y) == -572)
}

@MainActor
@Test("The offset takes the speed of the last row when both move by the same distance")
func offsetTakesTheSpeedOfTheLastRow() throws {
    let source = OneRow()
    let table = tableViewInATurn(with: source, distanceOfOffset: 428)
    let cell = try #require(table.visibleCells.first)
    cell.layer.addAdditiveAnimation(
        of: "position",
        from: NSValue(cgPoint: CGPoint(x: 0, y: 900)),
        duration: 0.1
    )
    table.animateOffsetWithLastRow(fromInset: 0)
    let durations = table.layer.additiveAnimations(of: "bounds.origin").reduce(into: [:]) {
        $0[($1.fromValue as? NSValue)?.cgPointValue.y ?? 0] = $1.duration
    }
    #expect(durations == [900: 0.1, -472: 0.3])
}

@MainActor
@Test("The offset's animations go on when the last row gets another one during a turn")
func animationsOfTheOffsetGoOnWhenTheLastRowGetsAnother() throws {
    let source = OneRow()
    let table = tableViewInATurn(with: source, distanceOfOffset: 428)
    let cell = try #require(table.visibleCells.first)
    let distance = NSValue(cgPoint: CGPoint(x: 0, y: 900))
    cell.layer.addAdditiveAnimation(of: "position", from: distance)
    table.animateOffsetWithLastRow(fromInset: 0)
    let first = table.layer.additiveAnimations(of: "bounds.origin")
    cell.layer.addAdditiveAnimation(of: "position", from: distance, key: "position-2")
    table.animateOffsetWithLastRow(fromInset: 0)
    let second = table.layer.additiveAnimations(of: "bounds.origin")
    #expect(first.count == 2)
    #expect(second.count == 3)
    #expect(first.allSatisfy { animation in second.contains { $0 === animation } })
}

/// Returns a table view at the end of one row of 800 points, with UIKit's animations of a turn to
/// landscape that takes 0.3 seconds.
@MainActor
private func tableViewInATurn(with source: OneRow, distanceOfOffset: CGFloat) -> UITableView {
    let table = UITableView(frame: CGRect(x: 0, y: 0, width: 874, height: 402))
    table.contentInsetAdjustmentBehavior = .never
    table.dataSource = source
    table.rowHeight = 800
    table.layoutIfNeeded()
    table.contentOffset.y = 398
    table.layer.addAdditiveAnimation(
        of: "bounds.size",
        from: NSValue(cgSize: CGSize(width: -472, height: 472))
    )
    table.layer.addAdditiveAnimation(
        of: "bounds.origin",
        from: NSValue(cgPoint: CGPoint(x: 0, y: distanceOfOffset))
    )
    return table
}

/// Gives a table view one empty row.
private final class OneRow: NSObject, UITableViewDataSource {
    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        1
    }

    func tableView(
        _ tableView: UITableView,
        cellForRowAt indexPath: IndexPath
    ) -> UITableViewCell {
        UITableViewCell()
    }
}

@MainActor
@Test("The last row of a table view starts a turn above the keyboard, which then gets lower")
func lastRowOfATableViewStaysAboveAKeyboardDuringATurn() async throws {
    let table = try await TableOfDocuments(paragraphs: 8)
    table.view.contentInset.bottom = 336
    table.view.contentOffset.y = table.end
    await table.turn {
        table.view.layoutIfNeeded()
        table.view.contentInset.bottom = 200
        table.view.contentOffset.y = table.end
    }
    let distance = try #require(table.distanceAtStartOfTurn)
    #expect(abs(distance + 336) < 1)
}

/// A cell that is as tall under the status bar as below it.
///
/// UIKit adds the safe area to the margins of a cell under the status bar. The height of a row then depends
/// on where the row was when UIKit last measured it, and that differs from run to run.
private final class DocumentCell: UITableViewCell {
    override var safeAreaInsets: UIEdgeInsets { .zero }
}

/// A table view whose rows size themselves, with a short question above each document, whose reader
/// is at the end.
@MainActor
private final class TableOfDocuments: NSObject, UITableViewDataSource {
    /// The margin at both sides of each document.
    ///
    /// The default one depends on the version of iOS.
    private static let sideMargin: CGFloat = 8

    let view: UITableView
    private var rows: Int
    private let paragraphs: Int

    /// The row that shows its text in a view of UIKit, if any.
    private let plainRow: Int?
    private let window: UIWindow

    init(
        rows: Int = 6,
        paragraphs: Int,
        isWide: Bool = false,
        plainRow: Int? = nil
    ) async throws {
        self.rows = rows
        self.paragraphs = paragraphs
        self.plainRow = plainRow
        view = UITableView(
            frame: CGRect(x: 0, y: 0, width: isWide ? 874 : 402, height: isWide ? 402 : 874)
        )
        window = try makeWindow()
        super.init()
        view.contentInsetAdjustmentBehavior = .never
        view.separatorStyle = .none
        view.register(DocumentCell.self, forCellReuseIdentifier: "row")
        view.dataSource = self
        window.addSubview(view)
        window.isHidden = false
        for _ in 0..<3 {
            window.layoutIfNeeded()
            view.scrollToRow(at: lastRow, at: .bottom, animated: false)
            await settle()
        }
        try #require(abs(view.contentOffset.y - end) < 1)
    }

    private var lastRow: IndexPath {
        IndexPath(row: rows - 1, section: 0)
    }

    /// The largest content offset at which the table view rests.
    var end: CGFloat {
        view.contentSize.height + view.contentInset.bottom - view.bounds.height
    }

    /// How far below the lower edge of the table view the last row ended when the animations of the
    /// latest turn began, or `nil` if the turn had no animation.
    private(set) var distanceAtStartOfTurn: CGFloat?

    /// The keys of the animations that the table view ran when the latest turn began, or `nil` if it
    /// ran none.
    private(set) var keysAtStartOfTurn: [String]?

    /// The keys of the animations that the container of the last document ran when the latest turn
    /// began, or `nil` if the document was not on screen.
    private(set) var keysOfLastDocumentAtStartOfTurn: [String]?

    /// The height of the last row when the latest turn began, or `nil` if it was not on screen.
    private(set) var heightOfLastRowAtStartOfTurn: CGFloat?

    /// Removes rows at the end, as an app does when someone deletes messages.
    func removeLastRows(_ count: Int) async {
        rows -= count
        view.deleteRows(
            at: (rows..<rows + count).map { IndexPath(row: $0, section: 0) },
            with: .none
        )
        await settle()
    }

    /// Swaps the width and the height of the table view with an animation, as turning the phone
    /// does.
    ///
    /// - Parameter change: A change that the app makes in the same animation, before the rows have
    ///   the new width.
    func turn(_ change: @escaping () -> Void = {}) async {
        UIView.animate(withDuration: 0.3) {
            self.view.frame.size = CGSize(
                width: self.view.frame.height,
                height: self.view.frame.width
            )
            change()
            self.window.layoutIfNeeded()
        }
        keysAtStartOfTurn = view.layer.animationKeys()
        heightOfLastRowAtStartOfTurn = lastCell?.bounds.height
        distanceAtStartOfTurn = distanceOfLastRowAtStartOfAnimations
        keysOfLastDocumentAtStartOfTurn = lastDocument?.superview.map {
            $0.layer.animationKeys() ?? []
        }
        await settle()
    }

    /// Swaps the width and the height of the table view with an animation that ends only in
    /// ``endTurn()``, and commits it.
    ///
    /// The views replace UIKit's animations of the rows in the commit.
    ///
    /// - Parameter changes: Other changes that UIKit makes in the turn, after the new size.
    func startTurn(changes: @escaping () -> Void = {}) {
        UIView.animate(withDuration: 3_600) {
            self.view.frame.size = CGSize(
                width: self.view.frame.height,
                height: self.view.frame.width
            )
            changes()
            self.window.layoutIfNeeded()
        }
        CATransaction.flush()
    }

    /// Ends the animation of a turn, and returns once every view has taken note of that and has the exact
    /// heights of its text on screen.
    func endTurn() async {
        removeAnimations()
        await showFrames(2)
        await settle()
        await showFrames(2)
    }

    /// The documents in the cells, also in those that the table view keeps for other rows.
    var documents: [MarkdownSurfaceView] {
        surfaces(in: view)
    }

    /// Takes the documents out of all cells, as cells do that get another content.
    func removeDocuments() {
        for document in documents {
            sequence(first: document, next: \.superview).lazy
                .compactMap { $0 as? UITableViewCell }.first?.contentConfiguration = nil
        }
        window.layoutIfNeeded()
    }

    /// Gives the row without a document a text of another length, as an app does that opens a long message.
    func changeRowWithoutADocument(paragraphs: Int) async {
        guard let plainRow, let cell = view.cellForRow(at: IndexPath(row: plainRow, section: 0))
        else {
            return
        }
        var label = UIListContentConfiguration.cell()
        label.text = Self.text(plainRow, of: paragraphs)
        cell.contentConfiguration = label
        view.performBatchUpdates(nil)
        await settle()
        await showFrames(2)
        await settle()
    }

    /// Scrolls to a distance below the top of a row's document, which has its exact height then, or below
    /// the top of a row without one.
    ///
    /// The row can keep the height of an estimate, and its cell centers the document in it.
    func scroll(toRow row: Int, distanceFromTop distance: CGFloat) async {
        for _ in 0..<3 {
            let top =
                surface(ofRow: row).map { $0.convert(CGPoint.zero, to: view).y }
                ?? view.rectForRow(at: IndexPath(row: row, section: 0)).minY
            view.contentOffset.y = top + distance
            await settle()
            await showFrames(2)
        }
        await settle()
        removeAnimations()
    }

    /// Ends the animations of the table view and of everything in it.
    private func removeAnimations() {
        for layer in sequence(
            first: [view.layer],
            next: { layers in
                let next = layers.flatMap { $0.sublayers ?? [] }
                return next.isEmpty ? nil : next
            }
        ).joined() {
            layer.removeAllAnimations()
        }
    }

    /// A line of a row's document.
    struct Line {
        let row: Int
        let fragment: LayoutFragmentID

        /// The offset in the fragment's text where the line starts.
        let start: Int
    }

    /// Returns the first line of a row's document that starts on screen or less than a point above it, or
    /// `nil` if the document is not there.
    ///
    /// The place of the reader stays with the same line.
    func firstLine(inRow row: Int) -> Line? {
        guard let surface = surface(ofRow: row), let layout = surface.layout else {
            return nil
        }
        let place = view.convert(CGPoint(x: 0, y: view.bounds.minY), to: surface).y
        for fragment in layout.fragments(in: CGRect(x: 0, y: place, width: 1, height: 200)) {
            let lines = fragment.layout.lines
            if let line = lines.firstIndex(where: { fragment.top + $0.bounds.minY > place - 1 }) {
                let start = fragment.layout.offset(closestTo: 0, onLine: line)
                return Line(row: row, fragment: fragment.id, start: start)
            }
        }
        return nil
    }

    /// Returns the distances from the upper edge of the table view down to a line, where the animations of
    /// both begin and where they end, or `nil` if the line is not laid out.
    func distanceFromTop(of line: Line) -> (atStart: CGFloat, atEnd: CGFloat)? {
        guard let surface = surface(ofRow: line.row),
            let fragment = surface.layout?.allFragments().first(where: { $0.id == line.fragment })
        else {
            return nil
        }
        let place = fragment.top + fragment.layout.caretRect(at: line.start).minY
        let distance = surface.convert(CGPoint(x: 0, y: place), to: view).y - view.bounds.minY
        let layers = sequence(first: surface.layer) { $0.superlayer }.prefix { $0 !== view.layer }
        let movesOfRow = layers.reduce(CGFloat(0)) { sum, layer in
            sum + layer.startOfAnimations(of: "position", \.cgPointValue.y)
                - layer.startOfAnimations(of: "bounds.size", \.cgSizeValue.height)
                * layer.anchorPoint.y
        }
        let moveOfOffset = view.layer.startOfAnimations(of: "bounds.origin", \.cgPointValue.y)
        return (distance + movesOfRow - moveOfOffset, distance)
    }

    private func surface(ofRow row: Int) -> MarkdownSurfaceView? {
        view.cellForRow(at: IndexPath(row: row, section: 0)).flatMap { surfaces(in: $0).first }
    }

    /// The view of the last document, or `nil` if it is not on screen.
    var lastDocument: MarkdownSurfaceView? {
        lastCell.flatMap { surfaces(in: $0).first }
    }

    /// The cell of the last document, or `nil` if it is not on screen.
    var lastCell: UITableViewCell? {
        view.cellForRow(at: lastRow)
    }

    private var distanceOfLastRowAtStartOfAnimations: CGFloat? {
        guard let cell = lastCell,
            view.layer.startOfAnimations(of: "bounds.size", \.cgSizeValue.width) != 0
        else {
            return nil
        }
        let rowEnd =
            cell.frame.maxY + cell.layer.startOfAnimations(of: "position", \.cgPointValue.y)
            + cell.layer.startOfAnimations(of: "bounds.size", \.cgSizeValue.height) / 2
        let visibleEnd =
            view.bounds.maxY + view.layer.startOfAnimations(of: "bounds.origin", \.cgPointValue.y)
            + view.layer.startOfAnimations(of: "bounds.size", \.cgSizeValue.height)
        return rowEnd - visibleEnd
    }

    /// Lays the window out before and after the documents on screen have their layouts.
    private func settle() async {
        for _ in 0..<4 {
            window.layoutIfNeeded()
            for surface in view.visibleCells.flatMap({ surfaces(in: $0) }) {
                await surface.layout?.waitForLayout()
            }
            await Task {}.value
        }
        window.layoutIfNeeded()
    }

    /// Returns the text of a document with a number of paragraphs, which all name the row.
    static func text(_ row: Int, of paragraphs: Int) -> String {
        let sentences = String(repeating: "The gauge was clean at the visit. ", count: 12)
        return (0..<paragraphs).map { "Paragraph \($0) of document \(row). " + sentences }
            .joined(separator: "\n\n")
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        rows
    }

    func tableView(
        _ tableView: UITableView,
        cellForRowAt indexPath: IndexPath
    ) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "row", for: indexPath)
        let row = indexPath.row
        let text =
            row.isMultiple(of: 2)
            ? "Question \(row) about the gauge at the lake?" : Self.text(row, of: paragraphs)
        guard row != plainRow else {
            var label = UIListContentConfiguration.cell()
            label.text = text
            cell.contentConfiguration = label
            return cell
        }
        cell.contentConfiguration = UIHostingConfiguration {
            Markdown(text)
        }
        .margins(.horizontal, Self.sideMargin)
        return cell
    }
}

extension CALayer {
    /// Adds an animation that brings a property from a distance to its value, as UIKit does.
    fileprivate func addAdditiveAnimation(
        of keyPath: String,
        from distance: NSValue,
        duration: CFTimeInterval = 0.3,
        key: String? = nil
    ) {
        let animation = CABasicAnimation(keyPath: keyPath)
        animation.isAdditive = true
        animation.fromValue = distance
        animation.duration = duration
        add(animation, forKey: key ?? keyPath)
    }

    /// Returns the sum of the values from which the additive animations of a property start.
    func startOfAnimations(
        of keyPath: String,
        _ value: KeyPath<NSValue, CGFloat>
    ) -> CGFloat {
        (animationKeys() ?? []).reduce(0) { sum, key in
            guard let animation = animation(forKey: key) as? CABasicAnimation,
                animation.isAdditive, animation.keyPath == keyPath,
                let start = animation.fromValue as? NSValue
            else {
                return sum
            }
            return sum + start[keyPath: value]
        }
    }
}
