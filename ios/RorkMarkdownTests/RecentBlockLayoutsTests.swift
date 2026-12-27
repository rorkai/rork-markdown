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
    case style, linkAddress, codeColors, images
}

/// Creates documents with one text that share their blocks until the test ends the frame.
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
        blocks = RecentBlockLayouts(byteLimit: .max) { [frames] in frames.schedule($0) }
    }

    /// Creates a document whose first layout has all the time that it needs, or none.
    func makeDocument(hasTime: Bool, changing change: LayoutInput? = nil) -> DocumentLayout {
        let layout = makeDocument(changing: change) { _ in }
        layout.recentBlockLayouts = blocks
        layout.synchronousBudget = hasTime ? .seconds(60) : .zero
        DocumentLayout.sharedFirstLayoutDeadline = nil
        defer { DocumentLayout.sharedFirstLayoutDeadline = nil }
        _ = layout.height(forProposedWidth: LayoutSample.width)
        return layout
    }

    /// Colors the code of the text, so that a new document has the colors before its first layout.
    func colorCode() async {
        await makeDocument(changing: .codeColors) { start in Task { start() } }.waitForLayout()
    }

    private func makeDocument(
        changing change: LayoutInput?,
        schedule: @escaping DocumentLayout.JobScheduler
    ) -> DocumentLayout {
        let document = DocumentStorage(
            width: 0,
            style: change == .style ? TextSize.largest.style : style,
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
private func texts(of layout: DocumentLayout) -> [String] {
    layout.fragments(in: CGRect(x: 0, y: 0, width: layout.width, height: layout.height))
        .map(\.layout.text)
}

@MainActor
@Test("A second view of a document in one frame has the first one's height without time of its own")
func secondViewHasTheHeightOfTheFirst() {
    let row = ViewsOfOneRow()
    let estimated = row.makeDocument(hasTime: false).height
    let first = row.makeDocument(hasTime: true)
    let second = row.makeDocument(hasTime: false)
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
        (.linkAddress, ViewsOfOneRow.lastRow),
        (.codeColors, ViewsOfOneRow.paragraph),
        (.images, nil),
    ]
)
private func secondViewTakesOnlyEqualBlocks(change: LayoutInput, lastText: String?) async {
    let row = ViewsOfOneRow()
    await row.colorCode()
    _ = row.makeDocument(hasTime: true)
    #expect(texts(of: row.makeDocument(hasTime: false, changing: change)).last == lastText)
}

@MainActor
@Test("The next frame drops the blocks that the views of a row shared")
func nextFrameDropsSharedBlocks() {
    let row = ViewsOfOneRow()
    _ = row.makeDocument(hasTime: true)
    row.frames.startNext()
    #expect(texts(of: row.makeDocument(hasTime: false)).isEmpty)
}
