import Observation
import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown

extension MarkdownScrollView {
    /// The heights of the items from top to bottom.
    fileprivate var heights: [CGFloat] {
        layout.items(in: -.infinity ..< .infinity).map(\.frame.height)
    }
}

/// A scroll view with documents in a window, whose paragraphs a test finds by their numbers.
@MainActor
private final class Screen {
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

@MainActor
@Test("Text on screen stays where it is while documents above and below come, go and grow")
func textStaysWhileItemsChange() async throws {
    let screen = try Screen(Array(10...20))
    await screen.settle()
    screen.scroll(to: 1_500)
    let earlier = try screen.top()
    func expectSamePlace(_ comment: Comment) throws {
        let now = try screen.top()
        #expect(now.item == earlier.item && now.block == earlier.block, comment)
        #expect(abs(now.distance - earlier.distance) < 0.5, comment)
    }
    screen.show(Array(1...20))
    try expectSamePlace("older items above")
    await screen.settle()
    try expectSamePlace("exact heights above")
    screen.documents[3]?.append("\n\n" + Screen.text(3, paragraphs: 20))
    screen.window.layoutIfNeeded()
    try expectSamePlace("a document above grew")
    screen.show(Array(5...30))
    await screen.settle()
    try expectSamePlace("items above went away and new ones came below")
    screen.documents[30]?.append("\n\n" + Screen.text(30))
    await screen.settle()
    try expectSamePlace("the last document grew")
}

@MainActor
@Test("A reader at the end follows the last document until they scroll up")
func readerAtTheEndFollows() async throws {
    let screen = try Screen(Array(1...8))
    screen.scroll(to: screen.list.contentSize.height - 600)
    await screen.settle()
    #expect(abs(screen.restBelow) < 1)
    let last = try #require(screen.documents[8])
    for _ in 0..<5 {
        last.append("\n\n" + Screen.text(8, paragraphs: 1))
        screen.window.layoutIfNeeded()
        #expect(abs(screen.restBelow) < 1)
    }
    screen.show(Array(1...9))
    await screen.settle()
    #expect(abs(screen.restBelow) < 1)
    screen.scroll(to: screen.list.contentOffset.y - 50)
    let earlier = try screen.top()
    screen.documents[9]?.append("\n\n" + Screen.text(9))
    await screen.settle()
    let now = try screen.top()
    #expect(now.item == earlier.item && abs(now.distance - earlier.distance) < 0.5)
    #expect(screen.restBelow > 100)
}

@MainActor
@Test(
    "A new width keeps the paragraph at the top of the screen, or below the bar there",
    arguments: [250.0, 700.0],
    [0.0, 300.0]
)
func newWidthKeepsTheParagraph(width: CGFloat, bar: CGFloat) async throws {
    let screen = try Screen(Array(1...20))
    screen.list.contentInset.top = bar
    screen.documents[5]?.append("\n\n" + Screen.text(5, paragraphs: 40))
    await screen.settle()
    screen.scroll(to: 3_000)
    let earlier = try screen.top()
    screen.window.frame.size.width = width
    screen.list.frame.size.width = width
    screen.window.layoutIfNeeded()
    await screen.settle()
    let now = try screen.top()
    #expect(now.item == earlier.item && now.block == earlier.block, "\(earlier) is now \(now)")
}

@MainActor
@Test("The view keeps views only for the documents on the screen and uses them again")
func viewsAreUsedAgain() async throws {
    let screen = try Screen(Array(1...60))
    await screen.settle()
    for offset in stride(from: 0, to: screen.list.contentSize.height - 600, by: 400) {
        screen.scroll(to: offset)
        let shown = screen.list.subviews.filter { $0 is MarkdownSurfaceView && !$0.isHidden }
        #expect((1...4).contains(shown.count))
    }
    #expect(screen.list.subviews.filter { $0 is MarkdownSurfaceView }.count < 8)
    screen.scroll(to: try #require(screen.list.frame(ofItem: 7)).minY - 10)
    let first = try #require(
        screen.list.subviews.filter { $0 is MarkdownSurfaceView && !$0.isHidden }
            .min { $0.frame.minY < $1.frame.minY } as? MarkdownSurfaceView
    )
    #expect(first.document === screen.documents[7])
    #expect(abs(first.frame.minY - screen.list.contentOffset.y - 10) < 1)
}

@MainActor
@Test("Text that comes onto the screen is drawn in the same frame")
func textIsDrawnInTheSameFrame() async throws {
    let screen = try Screen([])
    screen.list.apply(
        (0..<4).map { screen.item($0, text: Screen.text($0, paragraphs: 40)) }
    )
    await screen.settle()
    for offset in [0, 1_500, 4_000, 700, 750] {
        screen.scroll(to: CGFloat(offset))
        CATransaction.flush()
        let shown = screen.list.subviews.compactMap { $0 as? MarkdownSurfaceView }
            .filter { !$0.isHidden }
        #expect(!shown.isEmpty && shown.allSatisfy(showsTextOnScreen))
    }
}

@MainActor
@Test("Documents far from the screen give up their lines, and have them back before they show")
func farDocumentsHaveNoLines() async throws {
    let screen = try Screen(Array(1...40))
    let queue = IdleQueue(now: { 0 })
    screen.list.idleQueue = queue
    screen.documents.values.forEach { $0.isComplete = true }
    await screen.settle()
    let layouts = try (1...40).map { try #require(screen.documents[$0]?.storage?.layout) }
    let heights = screen.list.heights
    let last = screen.list.contentSize.height - 600
    for offset in Array(stride(from: 0, to: last, by: 300)) + [last, 6_000, 300, 0] {
        screen.scroll(to: offset)
        while queue.hasWaitingWork {
            queue.startTurn()
            queue.doWaitingWork()
        }
        await screen.settle()
        let places = screen.list.layout.items(in: -.infinity ..< .infinity)
        let withLines = zip(places, layouts).filter { !$1.allFragments().isEmpty }.map(\.0)
        let near = places.filter {
            $0.frame.maxY > offset - 600 && $0.frame.minY < offset + 1_200
        }
        #expect(Set(near.map(\.id)).isSubset(of: withLines.map(\.id)))
        #expect(withLines.allSatisfy { $0.frame.maxY > offset - 1_800 })
        #expect(withLines.allSatisfy { $0.frame.minY < offset + 2_400 })
        #expect(screen.list.heights == heights)
    }
    #expect(Set(layouts.prefix(3).map { $0.allFragments().count }) == [6])
}

@MainActor
@Observable
private final class Row {
    var text: String

    init(_ text: String) {
        self.text = text
    }
}

private struct RowView: View {
    let row: Row

    var body: some View {
        Text(row.text).frame(maxWidth: .infinity, alignment: .leading)
    }
}

@MainActor
@Test("A view of the app takes the height that it needs, also after it changes itself")
func viewsOfTheAppReportTheirHeights() async throws {
    let window = try makeWindow()
    window.rootViewController = UIViewController()
    let list = MarkdownScrollView(frame: .zero)
    list.contentInsetAdjustmentBehavior = .never
    list.frame = CGRect(x: 0, y: 0, width: 360, height: 600)
    window.rootViewController?.view.addSubview(list)
    window.isHidden = false
    let long = String(repeating: "A row with many words. ", count: 12)
    let rows = (0..<60).map { Row($0.isMultiple(of: 3) ? long : "Row \($0)") }
    let configurations = rows.map { row in
        UIHostingConfiguration { RowView(row: row) }.margins(.all, 0)
    }
    list.apply(
        zip(rows.indices, configurations).map {
            MarkdownScrollView.Item(
                id: $0,
                view: $1,
                estimatedHeight: 40,
                margins: .init(top: 10, leading: 0, bottom: 0, trailing: 0)
            )
        }
    )
    window.layoutIfNeeded()
    func views() -> [ContentItemView] {
        list.subviews.compactMap { $0 as? ContentItemView }.filter { !$0.isHidden }
            .sorted { $0.frame.minY < $1.frame.minY }
    }
    #expect(views()[0].frame.height > 60)
    #expect((20.0..<30.0).contains(views()[1].frame.height))

    list.contentOffset.y = 1_000
    window.layoutIfNeeded()
    let top = try #require(views().first { $0.frame.maxY > list.contentOffset.y })
    let distance = top.frame.minY - list.contentOffset.y
    let above = views().filter { $0.frame.maxY <= list.contentOffset.y }
    try #require(!above.isEmpty)
    for row in rows[0..<10] {
        row.text = long + long
    }
    for _ in 0..<100 where above.contains(where: { $0.frame.height < 150 }) {
        await mainRunLoopSleeps(times: 1)
        window.layoutIfNeeded()
    }
    #expect(abs(top.frame.minY - list.contentOffset.y - distance) < 0.5)

    for offset in stride(from: 0, to: list.contentSize.height, by: 300) {
        list.contentOffset.y = offset
        window.layoutIfNeeded()
        let shown = views().filter { $0.frame.intersects(list.bounds) }
        for (upper, lower) in zip(shown, shown.dropFirst()) {
            #expect(abs(lower.frame.minY - upper.frame.maxY - 10) < 0.5)
        }
    }
    #expect(list.subviews.filter { $0 is ContentItemView }.count < 40)
}

@MainActor
@Test("A view of the app has the same height under the status bar as anywhere else")
func heightOfAViewDoesNotDependOnItsPlace() async throws {
    let window = try makeWindow()
    let controller = UIViewController()
    controller.additionalSafeAreaInsets.top = 60
    window.rootViewController = controller
    let list = MarkdownScrollView(frame: .zero)
    list.contentInsetAdjustmentBehavior = .never
    list.frame = CGRect(x: 0, y: 0, width: 360, height: 600)
    controller.view.addSubview(list)
    window.isHidden = false
    list.apply(
        (0..<40).map { id in
            let configuration = UIHostingConfiguration { RowView(row: Row("Row \(id)")) }
            return MarkdownScrollView.Item(
                id: id,
                view: configuration.margins(.all, 0),
                estimatedHeight: 40
            )
        }
    )
    window.layoutIfNeeded()
    for _ in 0..<3 {
        await mainRunLoopSleeps(times: 1)
        window.layoutIfNeeded()
    }
    let heights = list.subviews.compactMap { $0 as? ContentItemView }.map(\.frame.height)
    #expect(heights.count > 10 && heights.allSatisfy { $0 == heights[0] }, "\(heights)")
}

/// Returns a section at the trailing side whose background is as wide as its text.
@MainActor
private func section(
    _ id: Int,
    _ items: [MarkdownScrollView.Item],
    hugsContent: Bool = true
) -> MarkdownScrollView.Section {
    var background = UIBackgroundConfiguration.clear()
    background.backgroundColor = .systemIndigo
    background.cornerRadius = 12
    var section = MarkdownScrollView.Section(id: id, items: items)
    section.margins = .init(top: 4, leading: 16, bottom: 4, trailing: 16)
    section.maximumWidth = 300
    section.alignment = .trailing
    section.hugsContent = hugsContent
    section.background = background
    return section
}

private let textMargins = NSDirectionalEdgeInsets(top: 8, leading: 12, bottom: 8, trailing: 12)

@MainActor
@Test("A list opens at its first item, or at its last one, also before it has a size")
func listOpensAtItsStartOrEnd() async throws {
    for (opensAtEnd, hasSize) in [(false, true), (false, false), (true, true), (true, false)] {
        let screen = try Screen([])
        screen.list.opensAtEnd = opensAtEnd
        if !hasSize {
            screen.list.frame = .zero
        }
        screen.show(Array(1...20))
        screen.list.frame = screen.window.bounds
        screen.window.layoutIfNeeded()
        await screen.settle()
        if opensAtEnd {
            #expect(abs(screen.restBelow) < 1 && screen.list.contentOffset.y > 1_000)
        } else {
            #expect(screen.list.contentOffset.y == 0)
        }
    }
}

@MainActor
@Test("A list opens at its top although its views are higher than their estimates")
func listOfHigherViewsOpensAtItsTop() throws {
    let screen = try Screen([])
    screen.list.apply(
        (1...5).map { id in
            let row = UIHostingConfiguration { Color.orange.frame(height: 200) }.margins(.all, 0)
            return .init(id: id, view: row, estimatedHeight: 60)
        }
    )
    screen.window.layoutIfNeeded()
    #expect(screen.list.contentOffset.y == 0)
    #expect(screen.list.heights.prefix(3) == [200, 200, 200])
}

@MainActor
@Test("A list without a width does no work")
func listWithoutAWidthIsIdle() async throws {
    let screen = try Screen([])
    screen.list.frame.size.width = 0
    screen.show([1, 2])
    #expect(!screen.list.isWaiting)
    screen.list.frame = screen.window.bounds
    screen.window.layoutIfNeeded()
    await screen.settle()
    #expect(screen.list.heights.allSatisfy { $0 > 100 })
}

@MainActor
@Test("A list at its end stays there when a bar covers a part of it", arguments: [true, false])
func listStaysAtItsEndUnderNewBars(opensBeforeWindow: Bool) async throws {
    let window = try makeWindow()
    window.frame = CGRect(x: 0, y: 0, width: 360, height: 600)
    let controller = UIViewController()
    let list = MarkdownScrollView(frame: CGRect(x: 0, y: 0, width: 360, height: 600))
    list.opensAtEnd = true
    let documents = (0..<20).map { MarkdownDocument(Screen.text($0), isComplete: false) }
    func open() {
        list.apply(documents.enumerated().map { .init(id: $0, document: $1) })
        list.layoutIfNeeded()
    }
    if opensBeforeWindow {
        open()
    }
    controller.view.addSubview(list)
    window.rootViewController = controller
    window.isHidden = false
    window.layoutIfNeeded()
    if !opensBeforeWindow {
        open()
    }
    func restBelow() -> CGFloat {
        list.contentSize.height + list.adjustedContentInset.bottom - list.contentOffset.y - 600
    }
    for insets in [
        UIEdgeInsets(top: 90, left: 0, bottom: 40, right: 0),
        UIEdgeInsets(top: 50, left: 0, bottom: 300, right: 0), .zero,
    ] {
        controller.additionalSafeAreaInsets = insets
        window.layoutIfNeeded()
        #expect(abs(restBelow()) < 1)
        documents[19].append("\n\nOne more paragraph for the end of the list.")
        window.layoutIfNeeded()
        #expect(abs(restBelow()) < 1)
    }
}

@MainActor
@Test("The text on the screen stays below a bar that gets taller")
func textStaysBelowATallerBar() async throws {
    let screen = try Screen(Array(1...20))
    screen.list.contentInsetAdjustmentBehavior = .always
    let controller = UIViewController()
    screen.window.rootViewController = controller
    controller.view.addSubview(screen.list)
    screen.window.layoutIfNeeded()
    await screen.settle()
    screen.scroll(to: 1_500)
    let view = try #require(screen.list.subviews.first { $0 is MarkdownSurfaceView })
    let distance = { view.frame.minY - screen.list.contentOffset.y }
    let earlier = distance() - screen.list.adjustedContentInset.top
    for height in [70.0, 20.0] {
        controller.additionalSafeAreaInsets.top = height
        screen.window.layoutIfNeeded()
        #expect(abs(distance() - screen.list.adjustedContentInset.top - earlier) < 0.5)
    }
}

@MainActor
@Test("The background of a section lies around its longest line at the side of the section")
func backgroundLiesAroundTheText() async throws {
    let screen = try Screen([])
    let text = "Yes, at noon."
    screen.list.apply([section(1, [screen.item(1, text: text, margins: textMargins)])])
    screen.window.layoutIfNeeded()
    let background = try #require(screen.backgrounds.first)
    let width = background.frame.width
    #expect(width < 150)
    await screen.settle()
    #expect(background.frame.width == width)
    let extent = try #require(screen.documents[1]?.storage?.layout.extent)
    #expect(extent.lowerBound == 0 && (60.0..<120.0).contains(extent.upperBound))
    #expect(background.frame.maxX == 344)
    #expect(abs(background.frame.width - extent.upperBound - 24) <= 1)
    #expect(background.frame.minY == 4)

    let view = try #require(screen.list.subviews.first { $0 is MarkdownSurfaceView })
    #expect(view.frame.minX == background.frame.minX + 12 && view.frame.width == 276)
    #expect(view.frame.minY == 12 && view.frame.maxY == background.frame.maxY - 8)
    let order = screen.list.subviews
    let container = try #require(background.superview)
    #expect(try #require(order.firstIndex(of: container)) < #require(order.firstIndex(of: view)))

    screen.list.semanticContentAttribute = .forceRightToLeft
    screen.window.layoutIfNeeded()
    await screen.settle()
    #expect(screen.backgrounds.first?.frame.minX == 16)
}

@MainActor
@Test("Items change their sections and their content under the same id")
func itemsChangeInPlace() async throws {
    let screen = try Screen([])
    let item = screen.item(1, text: "Yes, at noon.", margins: textMargins)
    screen.list.apply([section(1, [item], hugsContent: false)])
    screen.window.layoutIfNeeded()
    await screen.settle()
    #expect(screen.backgrounds.first?.frame.width == 300)
    screen.list.apply([section(1, [item])])
    screen.window.layoutIfNeeded()
    #expect(try #require(screen.backgrounds.first).frame.width < 150)
    for width in [0, 360.0] {
        screen.list.frame.size.width = width
        screen.window.layoutIfNeeded()
    }
    #expect(try #require(screen.backgrounds.first).frame.width < 150)

    let row = UIHostingConfiguration { Color.orange.frame(height: 80) }.margins(.all, 0)
    func shownViews() -> [UIView] {
        screen.list.subviews.filter { !$0.isHidden }
            .filter { $0 is ContentItemView || $0 is MarkdownSurfaceView }
    }
    screen.list.apply([.init(id: 1, view: row, estimatedHeight: 80)])
    screen.window.layoutIfNeeded()
    #expect(shownViews().count == 1 && shownViews().first is ContentItemView)
    #expect(screen.list.heights == [80] && screen.backgrounds.isEmpty)
    screen.list.apply([item])
    screen.window.layoutIfNeeded()
    #expect(shownViews().count == 1 && shownViews().first is MarkdownSurfaceView)
    #expect(screen.list.heights[0] < 60)

    screen.list.apply([screen.item(2, text: "")])
    screen.window.layoutIfNeeded()
    #expect(screen.list.heights == [0])
    screen.list.apply([.init(id: 2, view: row, estimatedHeight: 60)])
    screen.window.layoutIfNeeded()
    #expect(shownViews().count == 1 && screen.list.heights == [80])
}

@MainActor
@Test("A shorter document in place of the one at the top stays at the top")
func shorterDocumentTakesThePlace() async throws {
    let screen = try Screen(Array(1...20))
    screen.documents[5]?.append("\n\n" + Screen.text(5, paragraphs: 40))
    await screen.settle()
    screen.scroll(to: 3_000)
    #expect(try screen.top().item == 5)
    let summary = MarkdownDocument("A short summary.")
    screen.list.apply(
        (1...20).map { $0 == 5 ? .init(id: 5, document: summary) : screen.item($0) }
    )
    screen.window.layoutIfNeeded()
    let frame = try #require(screen.list.frame(ofItem: 5))
    #expect(frame.minY <= screen.list.contentOffset.y && frame.maxY > screen.list.contentOffset.y)
}

@MainActor
@Test("A document can move to another list and keeps its size up to date there")
func documentMovesToAnotherList() async throws {
    let first = try Screen([1])
    await first.settle()
    let document = try #require(first.documents[1])
    let second = try Screen([])
    second.list.apply([.init(id: 7, document: document)])
    second.window.layoutIfNeeded()
    first.list.frame.size.width = 250
    first.window.layoutIfNeeded()
    #expect(document.width == 360)
    let view = try #require(second.list.subviews.first { $0 is MarkdownSurfaceView })
    #expect((view as? MarkdownSurfaceView)?.document === document)
    #expect(!first.list.subviews.contains { $0 is MarkdownSurfaceView && !$0.isHidden })
    first.show([])
    let height = second.list.heights[0]
    document.append("\n\nOne more paragraph.")
    second.window.layoutIfNeeded()
    await document.storage?.layout.waitForLayout()
    #expect(second.list.heights[0] > height + 20)
}

@MainActor
@Test("A document that another view showed at its width comes back to the list as it was")
func documentComesBackFromAnotherView() async throws {
    let screen = try Screen(Array(1...6))
    await screen.settle()
    let heights = screen.list.heights
    let document = try #require(screen.documents[1])
    let page = MarkdownView(frame: CGRect(x: 0, y: 0, width: 200, height: 600))
    page.document = document
    screen.window.addSubview(page)
    screen.window.layoutIfNeeded()
    await screen.settle()
    #expect(document.width == 200)
    page.removeFromSuperview()
    screen.window.layoutIfNeeded()
    await screen.settle()
    #expect(document.width == 340)
    #expect(screen.list.heights == heights && screen.list.contentOffset.y == 0)
}

@MainActor
@Test("A background gets wider with the text that streams in and never narrower")
func backgroundGrowsWithTheText() async throws {
    let screen = try Screen([])
    screen.list.apply([section(1, [screen.item(1, text: "", margins: textMargins)])])
    screen.window.layoutIfNeeded()
    let document = try #require(screen.documents[1])
    var width: CGFloat = 0
    var shorterLines = 0
    var line: CGFloat = 0
    let text = "At noon the ferry leaves from the northern pier, and unbelievably long words wrap."
    for letter in text {
        document.append(String(letter))
        screen.window.layoutIfNeeded()
        await screen.settle()
        let latest = document.storage?.layout.extent?.upperBound ?? 0
        shorterLines += latest < line ? 1 : 0
        line = latest
        let background = try #require(screen.backgrounds.first)
        #expect(background.frame.width >= width && background.frame.width >= line + 24)
        #expect(background.frame.maxX == 344)
        width = background.frame.width
    }
    #expect(shorterLines > 0 && width <= 300)
}

@MainActor
@Test("A background follows the text on the screen when text below the screen makes it wider")
func backgroundGrowsWithTextBelowTheScreen() async throws {
    let screen = try Screen([])
    let long = Array(repeating: "Yes.", count: 40).joined(separator: "\n\n")
    let items = [long, "No."].enumerated().map {
        screen.item($0.offset, text: $0.element, margins: textMargins)
    }
    screen.list.apply([section(1, items)])
    screen.window.layoutIfNeeded()
    await screen.settle()
    let view = try #require(screen.list.subviews.first { $0 is MarkdownSurfaceView })
    let distance = { view.frame.minX - (screen.backgrounds.first?.frame.minX ?? 0) }
    #expect(distance() == 12)
    let width = screen.backgrounds[0].frame.width
    screen.documents[1]?.append(" That one is too far away.")
    await screen.documents[1]?.storage?.layout.waitForLayout()
    screen.window.layoutIfNeeded()
    #expect(screen.backgrounds[0].frame.width > width + 50 && distance() == 12)
}

@MainActor
@Test("One background holds a view of the app and the text below it")
func backgroundHoldsSeveralItems() async throws {
    let screen = try Screen([])
    let picture = UIHostingConfiguration { Color.orange.frame(height: 80) }.margins(.all, 0)
    let items = [
        MarkdownScrollView.Item(id: 1, view: picture, estimatedHeight: 50),
        screen.item(2, text: "The pier in the morning", margins: textMargins),
    ]
    screen.list.apply([section(1, items), section(2, [screen.item(3)])])
    screen.window.layoutIfNeeded()
    await screen.settle()
    try #require(screen.backgrounds.count == 2)
    let (first, second) = (screen.backgrounds[0].frame, screen.backgrounds[1].frame)
    let view = try #require(screen.list.subviews.first { $0 is ContentItemView })
    #expect(first.width == 300 && view.frame.width == 300 && view.frame.minY == first.minY)
    #expect(view.frame.height == 80 && first.height > 80 + 16 + 15)
    #expect(second.minY == first.maxY + 8)
}

@MainActor
@Test("A list without backgrounds makes no view for them, and others use theirs again")
func backgroundsAreUsedAgain() async throws {
    let plain = try Screen(Array(1...10))
    await plain.settle()
    plain.scroll(to: 500)
    #expect(!plain.list.subviews.flatMap(\.subviews).contains { $0 is SectionBackgroundView })

    let screen = try Screen([])
    screen.list.apply((1...60).map { section($0, [screen.item($0, text: Screen.text($0))]) })
    screen.window.layoutIfNeeded()
    await screen.settle()
    for offset in stride(from: 0, to: screen.list.contentSize.height - 600, by: 400) {
        screen.scroll(to: offset)
        let documents = screen.list.subviews.filter { $0 is MarkdownSurfaceView && !$0.isHidden }
        #expect(screen.backgrounds.count >= documents.count)
        for view in documents {
            #expect(
                screen.backgrounds.contains {
                    $0.frame.minY <= view.frame.minY && $0.frame.maxY >= view.frame.maxY
                }
            )
        }
    }
    let container = try #require(screen.backgrounds.first?.superview)
    #expect(container.subviews.count < 8)
    let views = screen.list.subviews
    let first = try #require(views.firstIndex { $0 is MarkdownSurfaceView })
    #expect(try #require(views.firstIndex(of: container)) < first)
}

@MainActor
@Test("A document of a list can have a look of its own")
func documentHasItsOwnLook() async throws {
    let screen = try Screen([])
    var small = MarkdownView.Configuration()
    small.font = .systemFont(ofSize: 10)
    screen.list.apply([
        screen.item(1), screen.item(2, text: Screen.text(1), configuration: small),
    ])
    screen.window.layoutIfNeeded()
    await screen.settle()
    #expect(screen.list.heights[1] < screen.list.heights[0] * 0.8)

    var large = MarkdownView.Configuration()
    large.font = .systemFont(ofSize: 30)
    let earlier = screen.list.heights
    screen.list.configuration = large
    screen.window.layoutIfNeeded()
    await screen.settle()
    #expect(screen.list.heights[0] > earlier[0] * 1.5 && screen.list.heights[1] == earlier[1])

    screen.list.apply([screen.item(1, configuration: small), screen.item(2)])
    screen.window.layoutIfNeeded()
    await screen.settle()
    #expect(screen.list.heights[0] == earlier[1] && screen.list.heights[1] > earlier[0] * 1.5)
}
