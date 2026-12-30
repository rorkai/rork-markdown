@testable import RorkMarkdown
import SwiftUI
import Testing
import UIKit

@MainActor
@Test("A reader at the end of a List stays there when a taller answer replaces a temporary row")
func readerAtTheEndOfAListSeesATallerAnswer() async throws {
    let chat = try await ListChat()
    try await chat.streamLastAnswer()
    let distanceBefore = chat.distanceFromEnd
    try await chat.change(animated: true) {
        $0.rows[3].isComplete = true
        $0.rows.removeLast()
        $0.rows.append(ListChat.Row(id: 100, text: "Three\n\nshort\n\nparagraphs"))
    }

    #expect(abs(distanceBefore) < 1)
    #expect(abs(chat.distanceFromEnd) < 1)
}

@MainActor
@Test("A reader at the end of a List stays there when an answer gets buttons as the app adds a row")
func readerAtTheEndOfAListSeesANewRowAndButtons() async throws {
    let chat = try await ListChat()
    try await chat.streamLastAnswer()
    let distanceBefore = chat.distanceFromEnd
    chat.changeAndLayOut {
        $0.rows[3].isComplete = true
        $0.rows.append(ListChat.Row(id: 100, text: "One more question?"))
    }
    chat.changeAndLayOut {
        $0.rows[3].hasButtons = true
    }
    await chat.settle()

    #expect(abs(distanceBefore) < 1)
    #expect(abs(chat.distanceFromEnd) < 1)
}

@MainActor
@Test(
    "An app that scrolls a List to an earlier row as its rows change gets there",
    arguments: [false, true]
)
func appScrollsAListAsItsRowsChange(animated: Bool) async throws {
    let chat = try await ListChat()
    try await chat.streamLastAnswer()
    try await chat.change(animated: animated, scrollsToRow: 1) {
        $0.rows[3].text += "\n\nLast words"
        $0.rows[3].isComplete = true
        $0.rows[3].hasButtons = true
        if animated {
            $0.rows.removeLast()
        }
        $0.rows.append(ListChat.Row(id: 100, text: "Three\n\nshort\n\nparagraphs"))
    }

    #expect(try abs(chat.distanceFromTop(ofRow: 1)) < 1)
}

@MainActor
@Test("An app that adds a long answer to a List and scrolls to its first line gets there")
func appScrollsAListToALongNewAnswer() async throws {
    let chat = try await ListChat()
    try await chat.streamLastAnswer()
    let paragraphs = (0..<40).map { "Paragraph \($0)" }.joined(separator: "\n\n")
    try await chat.change(animated: false, scrollsToRow: 100) {
        $0.rows[3].isComplete = true
        $0.rows.append(ListChat.Row(id: 100, text: paragraphs))
    }

    #expect(try abs(chat.distanceFromTop(ofRow: 5)) < 1)
}

/// A chat in a SwiftUI `List` whose rows a test changes.
@MainActor
private final class ListChat {
    struct Row: Identifiable {
        let id: Int
        var text: String
        var isComplete = true
        var hasButtons = false
    }

    @Observable
    final class Model {
        var rows: [Row]

        /// The row that the app last scrolled to the top, or `nil` if it has not scrolled.
        var rowAtTop: Int?

        init(rows: [Row]) {
            self.rows = rows
        }
    }

    private struct Content: View {
        let model: Model

        var body: some View {
            ScrollViewReader { scrollView in
                List(model.rows) { row in
                    VStack(alignment: .leading, spacing: 0) {
                        Markdown(row.text, isComplete: row.isComplete)
                        if row.hasButtons {
                            Color.clear.frame(height: 30)
                        }
                    }
                    .listRowInsets(EdgeInsets(top: 20, leading: 0, bottom: 20, trailing: 0))
                    .listRowSeparator(.hidden)
                }
                .listStyle(.plain)
                .onChange(of: model.rowAtTop) { _, row in
                    if let row {
                        scrollView.scrollTo(row, anchor: .top)
                    }
                }
            }
            .ignoresSafeArea()
        }
    }

    private let model: Model
    private let window: UIWindow
    private let list: UICollectionView

    init() async throws {
        let paragraphs = (0..<20).map { "Paragraph \($0)" }.joined(separator: "\n\n")
        var rows = (0..<4).map { Row(id: $0, text: paragraphs, isComplete: $0 < 3) }
        rows.append(Row(id: 4, text: "Thinking"))
        model = Model(rows: rows)
        let controller = UIHostingController(rootView: Content(model: model))
        window = try makeWindow()
        window.rootViewController = controller
        window.isHidden = false
        window.layoutIfNeeded()
        let lists: [UICollectionView] = Self.descendants(of: controller.view)
        list = try #require(lists.first)
        for _ in 0..<4 {
            await settle()
            list.contentOffset.y += distanceFromEnd
        }
        await settle()
    }

    /// How far the list is above the end of its content.
    var distanceFromEnd: CGFloat {
        list.contentSize.height + list.adjustedContentInset.bottom - list.bounds.height
            - list.contentOffset.y
    }

    func distanceFromTop(ofRow item: Int) throws -> CGFloat {
        let row = list.layoutAttributesForItem(at: IndexPath(item: item, section: 0))
        return try #require(row).frame.minY - list.contentOffset.y - list.adjustedContentInset.top
    }

    /// Adds text to the last answer, so that the views follow the end for other content too.
    func streamLastAnswer() async throws {
        for _ in 0..<2 {
            model.rows[3].text += "\n\nOne more paragraph"
            await settle()
        }
    }

    /// Changes the rows, and scrolls to the top of one in the same moment.
    func change(
        animated: Bool,
        scrollsToRow row: Int? = nil,
        _ change: (Model) -> Void
    ) async throws {
        withAnimation(animated ? .default : nil) {
            change(model)
        }
        model.rowAtTop = row
        await settle()
    }

    /// Changes the rows without an animation, and lays the list out in the same turn of the main actor.
    func changeAndLayOut(_ change: (Model) -> Void) {
        change(model)
        window.layoutIfNeeded()
    }

    /// Waits until the list has shown the frames in which SwiftUI and the views change its rows.
    func settle() async {
        await showFrames(6)
        for surface: MarkdownSurfaceView in Self.descendants(of: list) {
            await surface.layout?.waitForLayout()
        }
        window.layoutIfNeeded()
        await showFrames(2)
    }

    private static func descendants<View: UIView>(of view: UIView) -> [View] {
        view.subviews.flatMap { subview -> [View] in
            (subview as? View).map { [$0] } ?? descendants(of: subview)
        }
    }
}
