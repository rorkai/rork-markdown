import SwiftUI
import Testing
import UIKit

@testable import RorkMarkdown

@MainActor
@Test("A reader at the end of a stack stays there when the phone turns while a reply streams")
func readerAtTheEndOfAStackStaysThereAfterTwoTurns() async throws {
    let chat = try await StackOfDocuments()
    chat.scrollView.contentOffset.y = chat.end
    await chat.addText()
    for _ in 0..<2 {
        await chat.turn()
        #expect(abs(chat.distanceAtStartOfTurn) < 1)
        #expect(abs(chat.scrollView.contentOffset.y - chat.end) < 1)
        await chat.addText()
        #expect(abs(chat.scrollView.contentOffset.y - chat.end) < 1)
    }
}

@MainActor
@Test("A reader just above the end of a stack does not go to the end when the phone turns back")
func readerAboveTheEndOfAStackStaysAboveItAfterTwoTurns() async throws {
    let chat = try await StackOfDocuments()
    chat.scrollView.contentOffset.y = chat.end - 200
    await chat.turn()
    let distance = chat.end - chat.scrollView.contentOffset.y
    try #require(distance > 1)
    await chat.turn()
    #expect(chat.end - chat.scrollView.contentOffset.y > 100)
}

/// The status bar covers the end of the document above in portrait.
///
/// That document gets shorter in landscape and taller again when the phone turns back.
@MainActor
@Test("A reader above the end of a stack sees the same text after the phone turns and turns back")
func readerAboveTheEndOfAStackSeesTheSameTextAfterTwoTurns() async throws {
    let chat = try await StackOfDocuments()
    chat.scroll(toTopOf: 8)
    let distance = chat.distanceBelowBar(ofDocument: 8)
    for _ in 0..<2 {
        await chat.turn()
        #expect(abs(chat.distanceBelowBar(ofDocument: 8) - distance) < 1)
    }
}

/// A SwiftUI scroll view with a stack of documents, which fills the screen of a phone.
@MainActor
private final class StackOfDocuments {
    @Observable
    final class Content {
        var texts = (0..<12).map { row in
            (0...row % 4).map {
                "Part \($0) of document \(row). "
                    + String(repeating: "The gauge was clean at the visit. ", count: 6)
            }
            .joined(separator: "\n\n")
        }
    }

    let scrollView: UIScrollView
    private let content = Content()
    private let window: UIWindow
    private let controller: UIHostingController<AnyView>

    init() async throws {
        let content = content
        controller = UIHostingController(
            rootView: AnyView(
                ScrollView {
                    VStack(alignment: .leading, spacing: 20) {
                        ForEach(content.texts.indices, id: \.self) { index in
                            Markdown(
                                content.texts[index],
                                isComplete: index < content.texts.count - 1
                            )
                        }
                    }
                }
            )
        )
        window = try makeWindow()
        window.rootViewController = controller
        window.isHidden = false
        controller.view.frame = CGRect(x: 0, y: 0, width: 402, height: 874)
        controller.additionalSafeAreaInsets = UIEdgeInsets(top: 62, left: 0, bottom: 34, right: 0)
        window.layoutIfNeeded()
        scrollView = try #require(Self.scrollView(in: controller.view))
        await settle()
        try #require(end > 1_000)
    }

    /// The largest content offset at which the scroll view rests.
    var end: CGFloat {
        scrollView.contentSize.height + scrollView.adjustedContentInset.bottom
            - scrollView.bounds.height
    }

    /// How far above the end the scroll view was after the first layout pass of the latest turn.
    private(set) var distanceAtStartOfTurn: CGFloat = 0

    /// Scrolls until a document begins 10 points below the status bar.
    func scroll(toTopOf index: Int) {
        scrollView.contentOffset.y += distanceBelowBar(ofDocument: index) - 10
        window.layoutIfNeeded()
    }

    /// Returns the distance from the lower edge of the status bar down to a document.
    func distanceBelowBar(ofDocument index: Int) -> CGFloat {
        let tops = surfaces(in: scrollView).map { $0.convert(CGPoint.zero, to: scrollView).y }
        return tops.sorted()[index] - scrollView.contentOffset.y
            - scrollView.adjustedContentInset.top
    }

    /// Adds a line to the last document.
    func addText() async {
        content.texts[content.texts.count - 1] += "\n\nOne more line."
        await settle()
    }

    /// Swaps the width and the height of the screen, whose status bar shows only in portrait.
    func turn() async {
        let size = controller.view.frame.size
        controller.additionalSafeAreaInsets.top = size.width < size.height ? 0 : 62
        controller.view.frame.size = CGSize(width: size.height, height: size.width)
        window.layoutIfNeeded()
        distanceAtStartOfTurn = end - scrollView.contentOffset.y
        await settle()
    }

    /// Lays the window out until every document has its layout.
    private func settle() async {
        for _ in 0..<4 {
            window.layoutIfNeeded()
            for surface in surfaces(in: scrollView) {
                await surface.layout?.waitForLayout()
            }
            await Task {}.value
        }
        window.layoutIfNeeded()
    }

    private static func scrollView(in view: UIView) -> UIScrollView? {
        (view as? UIScrollView) ?? view.subviews.lazy.compactMap { scrollView(in: $0) }.first
    }
}
