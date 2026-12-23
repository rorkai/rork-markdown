import RorkMarkdown
import SwiftUI
import Testing
import UIKit

@MainActor
@Test("With scroll adjustment disabled, no change of a reply moves the content offset")
func disabledScrollAdjustmentKeepsTheOffset() async throws {
    let chat = try await HostedChat(isAdjustmentDisabled: true)
    chat.scroll(to: chat.top(ofReply: 1) + 300)
    let offset = chat.scrollView.contentOffset.y
    try await chat.change { $0.replies[0] += "\n\nOne more paragraph" }
    let afterChangeAbove = chat.scrollView.contentOffset.y
    try await chat.change { $0.spacing += 10 }
    let afterChangeInReply = chat.scrollView.contentOffset.y
    chat.scroll(to: chat.end)
    let end = chat.end
    try await chat.change { $0.replies[1] += "\n\nOne more paragraph" }

    #expect(afterChangeAbove == offset)
    #expect(afterChangeInReply == offset)
    #expect(chat.scrollView.contentOffset.y == end)
}

@MainActor
@Test("Scroll adjustment that is enabled again starts from where the reader is")
func scrollAdjustmentEnabledAgainStartsFromTheReader() async throws {
    let chat = try await HostedChat(isAdjustmentDisabled: true)
    chat.scroll(to: chat.end)
    let offset = chat.scrollView.contentOffset.y
    try await chat.change { $0.replies[1] += "\n\nOne more paragraph" }
    try await chat.change {
        $0.isAdjustmentDisabled = false
        $0.replies[1] += "\n\nOne more paragraph"
    }
    let afterChangeBelow = chat.scrollView.contentOffset.y
    chat.scroll(to: chat.end)
    try await chat.change { $0.replies[1] += "\n\nOne more paragraph" }
    let distanceToEnd = chat.end - chat.scrollView.contentOffset.y
    chat.scroll(to: chat.top(ofReply: 1) + 300)
    let offsetInReply = chat.scrollView.contentOffset.y
    try await chat.change { $0.spacing += 10 }

    #expect(afterChangeBelow == offset)
    #expect(abs(distanceToEnd) < 0.5)
    #expect(chat.scrollView.contentOffset.y > offsetInReply + 10)
}

/// Two replies in a `ScrollView` whose text, spacing and scroll adjustment a test changes.
@MainActor
private final class HostedChat {
    struct Content {
        var replies: [String]
        var spacing: CGFloat = 10
        var isAdjustmentDisabled: Bool
    }

    let scrollView: UIScrollView
    private var content: Content
    private let window: UIWindow
    private let controller: UIHostingController<AnyView>

    init(isAdjustmentDisabled: Bool) async throws {
        let paragraphs = (0..<40).map { "Paragraph \($0)" }.joined(separator: "\n\n")
        content = Content(
            replies: [paragraphs, paragraphs],
            isAdjustmentDisabled: isAdjustmentDisabled
        )
        controller = UIHostingController(rootView: Self.view(content))
        window = try makeWindow()
        window.rootViewController = controller
        window.isHidden = false
        window.layoutIfNeeded()
        scrollView = try #require(Self.descendants(of: controller.view).first)
        scrollView.contentInsetAdjustmentBehavior = .never
        try await settle { self.surfaces.count == 2 && self.showsWholeReplies }
    }

    /// The largest content offset at which the scroll view rests.
    var end: CGFloat {
        scrollView.contentSize.height - scrollView.bounds.height
    }

    func top(ofReply index: Int) -> CGFloat {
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
            self.scrollView.contentSize.height != height && self.showsWholeReplies
        }
    }

    /// Whether the content is exactly as tall as the replies.
    private var showsWholeReplies: Bool {
        let heights = surfaces.map(\.intrinsicContentSize.height)
        return abs(scrollView.contentSize.height - heights.reduce(0, +)) < 1
    }

    private var surfaces: [MarkdownSurfaceView] {
        Self.descendants(of: scrollView)
    }

    /// Lays the window out until a condition holds and every reply has its exact height, for at
    /// most five seconds.
    private func settle(until condition: () -> Bool) async throws {
        for _ in 0..<500 {
            window.layoutIfNeeded()
            for surface in surfaces {
                await surface.reply?.laidOut()
            }
            window.layoutIfNeeded()
            if condition() {
                return
            }
            try await Task.sleep(for: .milliseconds(10))
        }
        Issue.record("The scroll view never showed the change")
    }

    private static func view(_ content: Content) -> AnyView {
        AnyView(
            ScrollView {
                VStack(spacing: 0) {
                    ForEach(content.replies.indices, id: \.self) { index in
                        Markdown(content.replies[index], isComplete: false)
                    }
                }
            }
            .markdownBlockSpacing(content.spacing)
            .markdownScrollAdjustmentDisabled(content.isAdjustmentDisabled)
        )
    }

    private static func descendants<View: UIView>(of view: UIView) -> [View] {
        view.subviews.flatMap { subview -> [View] in
            (subview as? View).map { [$0] } ?? descendants(of: subview)
        }
    }
}
