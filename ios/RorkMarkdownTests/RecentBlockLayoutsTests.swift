import SwiftUI
import Testing
import UIKit

@testable import RorkMarkdown

/// Colors the whole code.
private struct WholeCodeHighlighter: MarkdownCodeHighlighter {
    func highlights(for code: MarkdownCode) -> [MarkdownCodeHighlight] {
        let whole = code.text.startIndex..<code.text.endIndex
        return [MarkdownCodeHighlight(range: whole, color: .red)]
    }
}

/// A value that the layout of a block depends on.
private enum LayoutInput: CaseIterable {
    case style, engine, linkAddress, codeColors, images
}

/// Creates replies with one text that share their blocks until the test ends the frame.
@MainActor
private final class ViewsOfOneRow {
    nonisolated static let lastRow = "Monday\t4 mm in the morning and 11 mm in the late afternoon"
    nonisolated static let paragraph = "The gauge was clean, and the water stood far below it."

    /// The addresses of the link have different scalars, and Swift's `==` calls them equal.
    private static func text(linkAddress: String = "x\u{301}\u{327}") -> String {
        """
        # Notes

        | Day | Rain |
        | --- | --- |
        | Monday | 4 mm in the morning and 11 mm in the late afternoon |

        The [gauge] was clean, and the water stood far below it.

        ```swift
        let level = 4
        ```

        ![The gauge](gauge.png)

        [gauge]: \(linkAddress)
        """
    }

    /// Holds the work of the next frame.
    let frames = HeldJobs()
    private let blocks: RecentBlockLayouts
    private let style = TextSize.standard.style
    private let codeColors = RecentCodeColors(byteLimit: 100_000)

    init() {
        blocks = RecentBlockLayouts { [frames] in frames.schedule($0) }
    }

    /// Creates a reply whose first layout has all the time that it needs, or none.
    func makeReply(hasTime: Bool, changing change: LayoutInput? = nil) -> ReplyLayout {
        let reply = makeReply(changing: change) { _ in }
        reply.recentBlockLayouts = blocks
        reply.synchronousBudget = hasTime ? .seconds(60) : .zero
        ReplyLayout.sharedFirstLayoutDeadline = nil
        defer { ReplyLayout.sharedFirstLayoutDeadline = nil }
        _ = reply.height(forProposedWidth: LayoutSample.width)
        return reply
    }

    /// Colors the code of the text, so that a new reply has the colors before its first layout.
    func colorCode() async {
        await makeReply(changing: .codeColors) { start in Task { start() } }.laidOut()
    }

    private func makeReply(
        changing change: LayoutInput?,
        schedule: @escaping ReplyLayout.JobScheduler
    ) -> ReplyLayout {
        let document = ReplyDocument(
            width: 0,
            style: change == .style ? TextSize.largest.style : style,
            laysOutTextWithCore: change != .engine,
            schedule: schedule
        )
        if change == .codeColors {
            document.layout.recentCodeColors = codeColors
            document.layout.codeHighlighter = CodeHighlighter(WholeCodeHighlighter())
        }
        document.layout.setImageRenderer(change == .images ? nil : ImageRenderer(BoxRenderer()))
        document.update(
            text: change == .linkAddress ? Self.text(linkAddress: "x\u{327}\u{301}") : Self.text(),
            isComplete: true
        )
        return document.layout
    }
}

@MainActor
private func texts(of reply: ReplyLayout) -> [String] {
    reply.units(in: CGRect(x: 0, y: 0, width: reply.width, height: reply.height))
        .map(\.layout.text)
}

@MainActor
@Test("A second view of a reply in one frame has the first one's height without time of its own")
func secondViewHasTheHeightOfTheFirst() {
    let row = ViewsOfOneRow()
    let estimated = row.makeReply(hasTime: false).height
    let first = row.makeReply(hasTime: true)
    let second = row.makeReply(hasTime: false)
    #expect(second.height == first.height)
    #expect(texts(of: second) == texts(of: first))
    #expect(!second.needsFirstLayout)
    #expect(estimated != first.height)
}

@MainActor
@Test(
    "A second view lays out the blocks itself that depend on a value which the first one lacks",
    arguments: [
        (LayoutInput.style, nil),
        (.engine, nil),
        (.linkAddress, ViewsOfOneRow.lastRow),
        (.codeColors, ViewsOfOneRow.paragraph),
        (.images, nil),
    ]
)
private func secondViewTakesOnlyEqualBlocks(change: LayoutInput, lastText: String?) async {
    let row = ViewsOfOneRow()
    await row.colorCode()
    _ = row.makeReply(hasTime: true)
    #expect(texts(of: row.makeReply(hasTime: false, changing: change)).last == lastText)
}

@MainActor
@Test("The next frame drops the blocks that the views of a row shared")
func nextFrameDropsSharedBlocks() {
    let row = ViewsOfOneRow()
    _ = row.makeReply(hasTime: true)
    row.frames.startNext()
    #expect(texts(of: row.makeReply(hasTime: false)).isEmpty)
}
