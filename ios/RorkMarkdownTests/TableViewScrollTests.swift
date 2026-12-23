import SwiftUI
import Testing
import UIKit

@testable import RorkMarkdown

@MainActor
@Test("A table view of replies opens at its top", arguments: [0, 10.1])
func tableViewOpensAtItsTop(topInset: CGFloat) async throws {
    let table = try await HostedTable(topInset: topInset)

    #expect(table.view.contentSize.height > table.view.bounds.height)
    #expect(abs(table.view.contentOffset.y + topInset) < 1)
}

@MainActor
@Test("Text added above the reader in a table view leaves its offset alone")
func textAboveTheReaderKeepsTheTableViewOffset() async throws {
    let table = try await HostedTable()
    table.view.contentOffset.y = 300
    try await table.change(row: 0) { "Another paragraph\n\n" + $0 }

    #expect(table.view.contentOffset.y == 300)
}

@MainActor
@Test("A reader at the end of a table view follows it as a reply grows")
func readerAtTheEndOfATableViewFollowsIt() async throws {
    let table = try await TableWithReply()
    table.view.contentOffset.y = table.end
    let end = table.end
    await table.change { $0.update(text: paragraphs(30), isComplete: false) }

    #expect(table.end > end)
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test("A table view stops following its end when the reader touches it while a reply grows")
func touchEndsFollowingInATableView() async throws {
    let table = try await TableWithReply()
    table.view.contentOffset.y = table.end
    let end = table.end
    await table.change {
        $0.update(text: paragraphs(30), isComplete: false)
    } beforeResize: {
        table.view.touchDown()
    }
    table.view.isTouched = false
    await table.change { $0.update(text: paragraphs(40), isComplete: false) }

    #expect(end > 0)
    #expect(table.end > end)
    #expect(table.view.contentOffset.y == end)
}

/// Returns text with a number of short paragraphs.
private func paragraphs(_ count: Int) -> String {
    (0..<count).map { "Paragraph \($0)" }.joined(separator: "\n\n")
}

/// A table view that counts as touched while a test says so, because a test cannot make a touch.
private final class TouchedTableView: UITableView {
    var isTouched = false

    override var isTracking: Bool { isTouched }

    /// Starts a touch that lands in the table view and stays there.
    func touchDown() {
        isTouched = true
        for case let recognizer as TouchDownRecognizer in gestureRecognizers ?? [] {
            recognizer.touchesBegan([], with: UIEvent())
        }
    }
}

/// A table view with a reply in its header, which is a little taller than the table view and gets
/// the reply's height after each change.
@MainActor
private struct TableWithReply {
    let view = TouchedTableView(frame: CGRect(x: 0, y: 0, width: 320, height: 480))
    private let window: UIWindow
    private let document = ReplyDocument(width: 320, style: TextSize.standard.style)
    private let surface = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: 320, height: 1))

    init() async throws {
        window = try makeWindow()
        view.contentInsetAdjustmentBehavior = .never
        surface.keepsVisibleContentInPlace = true
        surface.reply = document.layout
        window.addSubview(view)
        window.isHidden = false
        await change { $0.update(text: paragraphs(18), isComplete: false) }
        try #require(end > 0)
    }

    /// The largest content offset at which the table view rests.
    var end: CGFloat {
        max(0, view.contentSize.height - view.bounds.height)
    }

    /// Changes the reply, waits for its layout and gives the header the reply's new height.
    func change(
        _ update: (ReplyDocument) -> Void,
        beforeResize: () -> Void = {}
    ) async {
        update(document)
        await document.layout.laidOut()
        beforeResize()
        surface.frame.size.height = surface.intrinsicContentSize.height
        view.tableHeaderView = surface
        view.layoutIfNeeded()
        surface.layoutIfNeeded()
    }
}

/// A table view with a reply in each row, some of them taller than the table view.
@MainActor
private final class HostedTable {
    static let rowCount = 6

    let view = UITableView(frame: CGRect(x: 0, y: 0, width: 320, height: 480))
    private var replies: [String]
    private let window: UIWindow
    private var source: UITableViewDiffableDataSource<Int, Int>?

    init(topInset: CGFloat = 0) async throws {
        replies = (0..<Self.rowCount).map { row in
            (0..<20).map { "Paragraph \($0) of reply \(row)" }.joined(separator: "\n\n")
        }
        window = try makeWindow()
        view.contentInsetAdjustmentBehavior = .never
        view.contentInset.top = topInset
        view.register(UITableViewCell.self, forCellReuseIdentifier: "reply")
        source = UITableViewDiffableDataSource(tableView: view) { [weak self] table, path, row in
            let cell = table.dequeueReusableCell(withIdentifier: "reply", for: path)
            let text = self?.replies[row] ?? ""
            cell.contentConfiguration = UIHostingConfiguration {
                Markdown(text, isComplete: false)
            }
            return cell
        }
        window.addSubview(view)
        window.isHidden = false
        var snapshot = NSDiffableDataSourceSnapshot<Int, Int>()
        snapshot.appendSections([0])
        snapshot.appendItems(Array(0..<Self.rowCount))
        await source?.apply(snapshot, animatingDifferences: false)
        try await settle()
    }

    /// Changes the text of a row and waits until the row has its new height.
    func change(row: Int, _ update: (String) -> String) async throws {
        let height = view.contentSize.height
        replies[row] = update(replies[row])
        if var snapshot = source?.snapshot() {
            snapshot.reconfigureItems([row])
            await source?.apply(snapshot, animatingDifferences: false)
        }
        try await settle { self.view.contentSize.height != height }
    }

    /// Lays the window out until a condition holds and every row on screen is as tall as its reply.
    func settle(until condition: () -> Bool = { true }) async throws {
        for _ in 0..<1_000 {
            window.layoutIfNeeded()
            for surface in shownSurfaces {
                await surface.reply?.laidOut()
            }
            window.layoutIfNeeded()
            if condition(), showsWholeReplies {
                return
            }
            await Task.yield()
        }
        try #require(condition() && showsWholeReplies)
    }

    private var showsWholeReplies: Bool {
        let shown = shownSurfaces
        return !shown.isEmpty
            && shown.allSatisfy { abs($0.bounds.height - $0.intrinsicContentSize.height) < 1 }
    }

    private var shownSurfaces: [MarkdownSurfaceView] {
        view.visibleCells.flatMap { surfaces(in: $0) }
    }
}
