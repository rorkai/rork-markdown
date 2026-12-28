import RorkMarkdown
import SwiftUI
import Testing
import UIKit

@MainActor
@Test("Without scroll adjustment, no change of a document moves the content offset")
func disabledScrollAdjustmentKeepsTheOffset() async throws {
    let chat = try await HostedChat(.never)
    chat.scroll(to: chat.top(ofDocument: 1) + 300)
    let offset = chat.scrollView.contentOffset.y
    try await chat.change { $0.texts[0] += "\n\nOne more paragraph" }
    let afterChangeAbove = chat.scrollView.contentOffset.y
    try await chat.change { $0.spacing += 10 }
    let afterChangeInDocument = chat.scrollView.contentOffset.y
    chat.scroll(to: chat.end)
    let end = chat.end
    try await chat.change { $0.texts[1] += "\n\nOne more paragraph" }

    #expect(afterChangeAbove == offset)
    #expect(afterChangeInDocument == offset)
    #expect(chat.scrollView.contentOffset.y == end)
}

@MainActor
@Test("Scroll adjustment that is enabled again starts from where the reader is")
func scrollAdjustmentEnabledAgainStartsFromTheReader() async throws {
    let chat = try await HostedChat(.never)
    chat.scroll(to: chat.end)
    let offset = chat.scrollView.contentOffset.y
    try await chat.change { $0.texts[1] += "\n\nOne more paragraph" }
    try await chat.change {
        $0.adjustment = .automatic
        $0.texts[1] += "\n\nOne more paragraph"
    }
    let afterChangeBelow = chat.scrollView.contentOffset.y
    chat.scroll(to: chat.end)
    try await chat.change { $0.texts[1] += "\n\nOne more paragraph" }
    let distanceToEnd = chat.end - chat.scrollView.contentOffset.y
    chat.scroll(to: chat.top(ofDocument: 1) + 300)
    let offsetInDocument = chat.scrollView.contentOffset.y
    try await chat.change { $0.spacing += 10 }

    #expect(afterChangeBelow == offset)
    #expect(abs(distanceToEnd) < 0.5)
    #expect(chat.scrollView.contentOffset.y > offsetInDocument + 10)
}

@MainActor
@Test("The app follows the end itself, and the views keep the text of a reader above it")
func scrollPositionLeavesOnlyTheEndToTheApp() async throws {
    let chat = try await HostedChat(.scrollPosition)
    chat.scroll(to: chat.end)
    let end = chat.scrollView.contentOffset.y
    try await chat.change { $0.texts[1] += "\n\nOne more paragraph" }
    let afterChangeAtEnd = chat.scrollView.contentOffset.y
    chat.scroll(to: chat.end)
    chat.scroll(to: chat.top(ofDocument: 1) + 300)
    let distance = chat.scrollView.contentOffset.y - chat.top(ofDocument: 1)
    try await chat.change { $0.texts[0] += "\n\nOne more paragraph" }

    #expect(afterChangeAtEnd == end)
    #expect(abs(chat.scrollView.contentOffset.y - chat.top(ofDocument: 1) - distance) < 0.5)
}

/// Two documents in a `ScrollView` whose text, spacing and scroll adjustment a test changes.
@MainActor
private final class HostedChat {
    struct Content {
        var texts: [String]
        var spacing: CGFloat = 10
        var adjustment: MarkdownScrollAdjustment
    }

    let scrollView: UIScrollView
    private var content: Content
    private let window: UIWindow
    private let controller: UIHostingController<AnyView>

    init(_ adjustment: MarkdownScrollAdjustment) async throws {
        let paragraphs = (0..<40).map { "Paragraph \($0)" }.joined(separator: "\n\n")
        content = Content(texts: [paragraphs, paragraphs], adjustment: adjustment)
        controller = UIHostingController(rootView: Self.view(content))
        window = try makeWindow()
        window.rootViewController = controller
        window.isHidden = false
        window.layoutIfNeeded()
        let scrollViews: [UIScrollView] = Self.descendants(of: controller.view)
        scrollView = try #require(scrollViews.first)
        scrollView.contentInsetAdjustmentBehavior = .never
        try await settle { self.surfaces.count == 2 && self.showsWholeDocuments }
    }

    /// The largest content offset at which the scroll view rests.
    var end: CGFloat {
        scrollView.contentSize.height - scrollView.bounds.height
    }

    func top(ofDocument index: Int) -> CGFloat {
        surfaces.map { $0.convert(CGPoint.zero, to: scrollView).y }.sorted()[index]
    }

    func scroll(to offset: CGFloat) {
        scrollView.contentOffset.y = offset
        window.layoutIfNeeded()
    }

    /// Changes the content and waits until the scroll view has its new height.
    func change(_ update: (inout Content) -> Void) async throws {
        let height = scrollView.contentSize.height
        update(&content)
        controller.rootView = Self.view(content)
        try await settle {
            self.scrollView.contentSize.height != height && self.showsWholeDocuments
        }
    }

    /// Whether the content is exactly as tall as the documents.
    private var showsWholeDocuments: Bool {
        let heights = surfaces.map(\.intrinsicContentSize.height)
        return abs(scrollView.contentSize.height - heights.reduce(0, +)) < 1
    }

    private var surfaces: [MarkdownSurfaceView] {
        Self.descendants(of: scrollView)
    }

    /// Lays the window out until a condition holds and every document has its exact height.
    private func settle(until condition: () -> Bool) async throws {
        for _ in 0..<1_000 {
            window.layoutIfNeeded()
            for surface in surfaces {
                await surface.layout?.waitForLayout()
            }
            window.layoutIfNeeded()
            if condition() {
                return
            }
            await Task.yield()
        }
        try #require(condition())
    }

    private static func view(_ content: Content) -> AnyView {
        AnyView(
            ScrollView {
                VStack(spacing: 0) {
                    ForEach(content.texts.indices, id: \.self) { index in
                        Markdown(content.texts[index], isComplete: false)
                    }
                }
            }
            .markdownBlockSpacing(content.spacing)
            .markdownScrollAdjustment(content.adjustment)
        )
    }

    private static func descendants<View: UIView>(of view: UIView) -> [View] {
        view.subviews.flatMap { subview -> [View] in
            (subview as? View).map { [$0] } ?? descendants(of: subview)
        }
    }
}
