import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown
@testable import RorkMarkdownScrollView

extension ListScreen {
    /// Shows documents and views of the app, where a text that starts with `@` is that of a view.
    convenience init(items: [String]) throws {
        try self.init([])
        list.isSelectable = true
        show(items: items)
    }

    func show(items: [String]) {
        list.apply(
            items.enumerated().map { id, text in
                text.hasPrefix("@")
                    ? itemOfView(id, text: String(text.dropFirst())) : item(id, text: text)
            }
        )
        window.layoutIfNeeded()
    }

    /// Returns an item with a view of the app that is 40 points high.
    func itemOfView(_ id: Int, text: String) -> MarkdownScrollView.Item {
        .init(
            id: id,
            view: UIHostingConfiguration { Text(text).frame(height: 40) },
            estimatedHeight: 40,
            text: text,
            margins: .init(top: 10, leading: 10, bottom: 0, trailing: 10)
        )
    }

    /// Returns the place a number of characters after the first one of an item.
    func position(_ offset: Int, in item: Int) throws -> UITextPosition {
        let frame = try #require(list.frame(ofItem: item))
        let corner = CGPoint(x: frame.minX, y: frame.minY + 1)
        let start = try #require(list.closestPosition(to: corner))
        return try #require(list.position(from: start, offset: offset))
    }

    func select(from start: UITextPosition, to end: UITextPosition) {
        list.selectionDisplay?.isActivated = true
        list.inputDelegate?.selectionWillChange(list)
        list.selectedTextRange = list.textRange(from: start, to: end)
        list.inputDelegate?.selectionDidChange(list)
        window.layoutIfNeeded()
    }

    /// The number of rectangles of the highlight near the screen, or `nil` if one of them or a handle
    /// there is not at the selected text.
    var highlightCount: Int? {
        guard let view = list.selectionDisplay?.highlightView, let selection = list.layout.selection
        else {
            return nil
        }
        let area = list.selectionArea
        func near(_ rects: [CGRect]) -> [CGRect] {
            rects.filter { $0.maxY > area.minY && $0.minY < area.maxY }
        }
        var known: [UInt64: KnownSelectionRects] = [:]
        let expected = list.selectionRects(of: selection, in: area, known: &known)
        let ofUIKit = near(view.selectionRects.map(\.rect))
        let onScreen = expected.filter {
            list.documentViews[$0.item] != nil || list.contentViews[$0.item] != nil
        }
        let shown = near(onScreen.map(\.rect)).filter { !$0.isEmpty }
        let areAtText =
            areSame(ofUIKit, near(expected.map(\.rect)))
            && areSame(near(highlights.map(\.rect)), shown)
        return areAtText ? shown.count : nil
    }

    /// Returns whether rectangles are the same up to the rounding to pixels.
    private func areSame(_ first: [CGRect], _ second: [CGRect]) -> Bool {
        first.count == second.count
            && zip(first, second).allSatisfy {
                abs($0.minX - $1.minX) < 0.5 && abs($0.minY - $1.minY) < 0.5
                    && abs($0.maxX - $1.maxX) < 0.5 && abs($0.maxY - $1.maxY) < 0.5
            }
    }

    /// The rectangles that the documents and the views of the list highlight, in the order of the text,
    /// with their colors.
    var highlights: [(rect: CGRect, color: UIColor?)] {
        list.order.flatMap { number -> [(rect: CGRect, color: UIColor?)] in
            if let view = list.documentViews[number] {
                return view.highlightedRects.filter { !$0.rect.isEmpty }.map {
                    (view.convert($0.rect, to: list), view.selectionHighlightColor)
                }
            }
            guard let view = list.contentViews[number], let color = view.highlightColor else {
                return []
            }
            return [(view.frame, color)]
        }
    }

    var selectedText: String? {
        list.selectedTextRange.flatMap(list.text(in:))
    }
}

@MainActor
@Test("A selection goes over documents and a view, and the copy keeps their structure")
func selectionGoesOverItems() async throws {
    let screen = try ListScreen(items: [
        "## Plan\n\nOne *two*", "> Later", "@Is it *new*?", "- a\n- b",
    ])
    await screen.settle()
    try screen.select(from: screen.position(6, in: 3), to: screen.position(1, in: 0))
    #expect(screen.selectedText == "lan\n\nOne two\n\nLater\n\nIs it *new*?\n\n•\ta\n•\t")
    #expect(
        screen.list.selectedMarkdown
            == "## lan\n\nOne *two*\n\n> Later\n\nIs it \\*new\\*?\n\n- a"
    )
    #expect(screen.highlightCount == 6)

    screen.list.selectAll(nil)
    #expect(screen.selectedText?.hasPrefix("Plan") == true)
    #expect(screen.selectedText?.hasSuffix("•\tb") == true)
    #expect(
        screen.list.copiedItems().html
            == CopiedItems.openingOfHTML + """
                <h2>Plan</h2><p>One <em>two</em></p><blockquote><p>Later</p></blockquote>\
                <p>Is it *new*?</p><ul><li>a</li><li>b</li></ul>
                """
    )
}

@MainActor
@Test("A selection stays on its text while documents above, inside and below it grow")
func selectionStaysWhileTextStreams() async throws {
    let screen = try ListScreen(items: (0..<6).map { ListScreen.text($0, paragraphs: 3) })
    await screen.settle()
    screen.scroll(to: 300)
    try screen.select(from: screen.position(5, in: 1), to: screen.position(12, in: 3))
    let earlier = try #require(screen.selectedText)
    for item in [0, 5] {
        for _ in 0..<4 {
            screen.documents[item]?.append("\n\n" + ListScreen.text(item, paragraphs: 2))
            screen.window.layoutIfNeeded()
            #expect(screen.highlightCount != nil)
            #expect(screen.selectedText == earlier)
        }
        await screen.settle()
        #expect(screen.highlightCount != nil)
        #expect(screen.selectedText == earlier)
    }
    screen.documents[2]?.append(" And more.")
    await screen.settle()
    #expect(screen.highlightCount != nil)
    #expect(screen.selectedText?.contains("And more.\n\nItem 3") == true)

    screen.list.selectAll(nil)
    screen.window.layoutIfNeeded()
    #expect(screen.highlightCount != nil)
    screen.documents[5]?.append(" The end.")
    await screen.settle()
    #expect(screen.selectedText?.hasSuffix("The end.") == true)
    #expect(screen.highlightCount != nil)
}

@MainActor
@Test("A selection ends when the text before an end of it changes, and moves with a lost item")
func selectionEndsWithItsText() async throws {
    let screen = try ListScreen(items: ["One", "b&am", "Three", "Four"])
    await screen.settle()
    try screen.select(from: screen.position(1, in: 0), to: screen.position(4, in: 1))
    screen.documents[1]?.append("p; c")
    await screen.settle()
    #expect(screen.list.selectedTextRange == nil)
    #expect(screen.highlights.isEmpty)
    #expect(screen.list.selectionDisplay?.highlightView.isHidden == true)

    try screen.select(from: screen.position(1, in: 0), to: screen.position(2, in: 3))
    screen.show(items: ["One", "b&amp; c", "Three"])
    #expect(screen.selectedText == "ne\n\nb& c\n\nThree")
    #expect(screen.highlightCount == 3)
}

@MainActor
@Test("A selection reaches into a document that is not laid out yet, and so does its copy")
func selectionReachesDocumentWithoutLayout() async throws {
    let screen = try ListScreen(items: (0..<8).map { ListScreen.text($0, paragraphs: 12) })
    let last = try #require(screen.documents[7]?.storage?.layout)
    #expect(last.textEnd == nil)
    screen.list.selectionDisplay?.isActivated = true
    screen.list.selectAll(nil)
    screen.window.layoutIfNeeded()
    #expect(screen.highlightCount != nil)
    let end = "7 part 11 with words that fill more than one line on a phone."
    #expect(screen.selectedText?.hasSuffix(end) == true)
    let range = try #require(screen.list.selectedTextRange)
    let edge = screen.list.caretRect(for: range.end)
    #expect(abs(edge.maxY - screen.list.contentSize.height) < 1)

    await screen.settle()
    screen.scroll(to: screen.list.contentSize.height - 600)
    let caret = screen.list.caretRect(for: range.end)
    #expect(caret.height < 30 && abs(caret.maxY - screen.list.contentSize.height) < 1)
    #expect(screen.highlightCount != nil)
    let handle = try #require(screen.list.selectionDisplay?.handleViews.last)
    #expect(handle.convert(handle.bounds, to: screen.list).intersects(caret))
}

@MainActor
@Test("The highlight lies inside the background of a section and has the color of the section")
func highlightHasTheColorOfTheSection() async throws {
    let screen = try ListScreen(items: [])
    let sections = [(1, UIColor.white), (2, nil)].map { id, color in
        var section = MarkdownScrollView.Section(
            id: id,
            items: [screen.item(id, text: "Yes, at noon.\n\n- At the gate")]
        )
        section.maximumWidth = 300
        section.alignment = .trailing
        section.hugsContent = true
        section.background = .clear()
        section.selectionHighlightColor = color
        return section
    }
    screen.list.apply(sections)
    screen.window.layoutIfNeeded()
    await screen.settle()
    screen.list.selectionDisplay?.isActivated = true
    screen.list.selectAll(nil)
    screen.window.layoutIfNeeded()
    #expect(screen.highlightCount == 4)
    let parts = screen.highlights
    #expect(parts.map { $0.color == .white } == [true, true, false, false])
    #expect(screen.backgrounds.count == 2)
    for (background, own) in zip(screen.backgrounds, [parts.prefix(2), parts.suffix(2)]) {
        #expect(background.frame.minX > 150)
        #expect(own.allSatisfy { background.frame.contains($0.rect) })
    }
    let text = try #require(screen.list.selectedTextRange.flatMap(screen.list.text(in:)))
    #expect(text == "Yes, at noon.\n\n•\tAt the gate\n\nYes, at noon.\n\n•\tAt the gate")
}

@MainActor
@Test(
    "A selection ends when another document takes the place of the one with an end",
    arguments: [0, 2]
)
func selectionEndsWithItsDocument(item: Int) async throws {
    let screen = try ListScreen(items: ["One", "Two", "Three"])
    await screen.settle()
    try screen.select(from: screen.position(1, in: 0), to: screen.position(2, in: 2))
    var items = [
        screen.item(0), .init(id: 1, document: MarkdownDocument("Middle")), screen.item(2),
    ]
    screen.list.apply(items)
    #expect(screen.selectedText == "ne\n\nMiddle\n\nTh")
    items[item] = .init(id: item, document: MarkdownDocument("Other"))
    screen.list.apply(items)
    #expect(screen.list.selectedTextRange == nil)
}

@MainActor
@Test(
    "A selection ends when a view takes the place of the document with an end",
    arguments: [0, 2]
)
func selectionEndsWhenAViewTakesItsPlace(item: Int) async throws {
    var texts = ["One", "Two", "Three"]
    let screen = try ListScreen(items: texts)
    await screen.settle()
    try screen.select(from: screen.position(1, in: 0), to: screen.position(2, in: 2))
    texts[1] = "@Middle"
    screen.show(items: texts)
    #expect(screen.selectedText == "ne\n\nMiddle\n\nTh")
    #expect(screen.highlightCount == 3)
    texts[item] = "@Other"
    screen.show(items: texts)
    #expect(screen.list.selectedTextRange == nil)
    #expect(screen.highlights.isEmpty)
}

@MainActor
@Test("Another document in the middle of a selection gets its own highlight")
func highlightFollowsAnotherDocument() async throws {
    let screen = try ListScreen(items: ["One", "iiii", "Three"])
    await screen.settle()
    try screen.select(from: screen.position(1, in: 0), to: screen.position(2, in: 2))
    screen.list.apply([
        screen.item(0), .init(id: 1, document: MarkdownDocument("WWWW")), screen.item(2),
    ])
    screen.window.layoutIfNeeded()
    #expect(screen.selectedText == "ne\n\nWWWW\n\nTh")
    #expect(screen.highlightCount == 3)
}

@MainActor
@Test("Another view of the same size in the middle of a selection gets the highlight")
func highlightFollowsAnotherView() async throws {
    let screen = try ListScreen(items: ["One", "@Two", "Three"])
    await screen.settle()
    try screen.select(from: screen.position(1, in: 0), to: screen.position(2, in: 2))
    screen.list.apply([screen.item(0), screen.itemOfView(7, text: "Six"), screen.item(2)])
    screen.window.layoutIfNeeded()
    #expect(screen.selectedText == "ne\n\nSix\n\nTh")
    #expect(screen.highlightCount == 3)
}

@MainActor
@Test("Items that come back on screen show their part of the highlight in that frame")
func highlightComesBackWithItsItems() async throws {
    let screen = try ListScreen(
        items: ["Before", "@A view"] + (2..<40).map { ListScreen.text($0) }
    )
    await screen.settle()
    try screen.select(from: screen.position(2, in: 0), to: screen.position(90, in: 2))
    let highlights = screen.highlights
    #expect(try #require(screen.highlightCount) > 3)

    for offset in [100.0, 6_000] {
        screen.scroll(to: offset)
        #expect(screen.highlights.count < highlights.count)
        screen.scroll(to: 0)
        #expect(screen.highlightCount == highlights.count)
        #expect(screen.highlights.map(\.color) == highlights.map(\.color))
    }
}

@MainActor
@Test("The highlight goes away with the selection, and a question about other text leaves it")
func highlightShowsOnlyTheSelection() async throws {
    let screen = try ListScreen(items: ["One", "Two"])
    await screen.settle()
    try screen.select(from: screen.position(0, in: 0), to: screen.position(3, in: 0))
    let other = screen.list.textRange(
        from: try screen.position(0, in: 1),
        to: try screen.position(3, in: 1)
    )
    let frame = try #require(screen.list.frame(ofItem: 1))
    #expect(try screen.list.firstRect(for: #require(other)).minY == frame.minY)
    #expect(screen.highlightCount == 1)
    let both = screen.list.textRange(
        from: try screen.position(1, in: 0),
        to: try screen.position(1, in: 1)
    )
    #expect(try screen.list.text(in: #require(both)) == "ne\n\nT")
    screen.list.isSelectable = false
    screen.window.layoutIfNeeded()
    #expect(screen.highlights.isEmpty && screen.list.selectedTextRange == nil)
}

@MainActor
@Test("The highlight and the handles stay in a narrow section and at the text beside a view")
func highlightStaysInTheSection() async throws {
    let screen = try ListScreen(items: [])
    var section = MarkdownScrollView.Section(
        id: 1,
        items: [screen.item(1, text: "Yes.\\\nAt noon.")]
    )
    section.hugsContent = true
    let view = UIHostingConfiguration { Color.orange.frame(height: 80) }.margins(.all, 0)
    let picture = MarkdownScrollView.Section(
        id: 2,
        items: [.init(id: 2, view: view, estimatedHeight: 80, text: "Orange")]
    )
    screen.list.apply([section, picture])
    screen.window.layoutIfNeeded()
    await screen.settle()
    let text = try #require(screen.list.frame(ofItem: 1))
    let start = try screen.position(0, in: 1)
    let picturePlace = try #require(screen.list.frame(ofItem: 2))
    let edge = try #require(
        screen.list.closestPosition(to: CGPoint(x: 100, y: picturePlace.minY + 10))
    )
    screen.select(from: start, to: edge)
    #expect(screen.highlightCount == 2)
    #expect(screen.highlights.allSatisfy { $0.rect.maxX <= text.maxX + 0.01 })
    let handles = try #require(screen.list.handles)
    #expect(handles.end.maxY <= text.maxY && handles.end.height > 10)
    #expect(screen.selectedText == "Yes.\nAt noon.")
}

/// The rectangles of a line come from left to right, so the first one holds the end here.
@MainActor
@Test("The handles stand at the ends of a selection that starts on the right")
func handlesStandAtTheEndsInHebrew() async throws {
    let screen = try ListScreen(items: ["אחת two שלוש four"])
    await screen.settle()
    let list = screen.list
    screen.select(from: list.beginningOfDocument, to: list.endOfDocument)
    let selection = try #require(list.layout.selection)
    let handles = try #require(list.handles)
    let (start, end) = (
        list.caret(at: selection.start), list.caret(at: selection.end, isUpstream: true)
    )
    #expect(start.minX > end.minX + 50)
    #expect(abs(handles.start.minX - start.minX) < 0.5)
    #expect(abs(handles.end.minX - end.minX) < 0.5)
}

@MainActor
@Test("The highlight follows a text that a wider one below it moves sideways")
func highlightFollowsTextThatMovesSideways() async throws {
    let screen = try ListScreen(items: [])
    let items = ["Yes.", "No."].enumerated().map { screen.item($0.offset, text: $0.element) }
    var section = MarkdownScrollView.Section(id: 1, items: items)
    section.alignment = .trailing
    section.hugsContent = true
    screen.list.apply([section])
    screen.window.layoutIfNeeded()
    await screen.settle()
    try screen.select(from: screen.position(0, in: 0), to: screen.position(3, in: 0))
    let earlier = screen.highlights.map(\.rect)
    screen.documents[1]?.append(" That one is too far away.")
    await screen.settle()
    #expect(screen.highlightCount == 1)
    #expect(screen.highlights[0].rect.minX < earlier[0].minX - 50)
}
