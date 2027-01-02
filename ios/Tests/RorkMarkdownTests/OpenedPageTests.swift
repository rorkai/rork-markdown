import Testing
import UIKit

@testable import RorkMarkdown

/// Where a page rests after it opens, when its text seems to fit on the screen until it has its height.
@MainActor
struct OpenedPageTests {
    @Test(
        "A page whose text is taller than the screen opens at its top and stays there",
        arguments: [false, true]
    )
    func tallTextOpensAtItsTop(isComplete: Bool) async throws {
        let page = try OpenedPage(sentenceCount: 90, isComplete: isComplete)
        await page.settle()
        try #require(page.end > 400)
        #expect(page.view.contentOffset.y == page.top)
        if !isComplete {
            let end = page.end
            await page.grow(sentenceCount: 2)
            try #require(page.end > end + 20)
            #expect(page.view.contentOffset.y == page.top)
        }
    }

    @Test("A short text that grows past the end of the screen takes the reader along")
    func textThatGrowsPastTheScreenIsFollowed() async throws {
        let page = try OpenedPage(sentenceCount: 1, isComplete: false)
        await page.settle()
        try #require(page.end == page.top)
        for _ in 0..<30 {
            await page.grow(sentenceCount: 3)
        }
        try #require(page.end > 400)
        #expect(abs(page.view.contentOffset.y - page.end) < 1)
    }

    /// The app shows a picture below the text, for example.
    @Test("A page stays at its top if other content makes it too tall before its text grows")
    func textThatGrowsInAPageThatIsTooTallIsNotFollowed() async throws {
        let page = try OpenedPage(sentenceCount: 1, isComplete: false)
        await page.settle()
        try #require(page.end == page.top)
        page.addView(height: 1_200)
        await page.settle()
        try #require(page.end > 200)
        await page.grow(sentenceCount: 3)
        #expect(page.view.contentOffset.y == page.top)
    }

    /// A chat gets a long message and then a short answer, or only an answer that starts with a long text.
    ///
    /// SwiftUI scrolls such a page to its end by itself until the first drag, and after that only the views do.
    @Test(
        "A reader who has dragged a short page follows a later text that grows",
        arguments: [false, true]
    )
    func laterTextThatGrowsIsFollowed(isLong: Bool) async throws {
        let page = try OpenedPage(sentenceCount: 1, isComplete: true)
        await page.settle()
        try #require(page.end == page.top)
        try await page.drag()
        if !isLong {
            page.addView(height: 1_200)
            await page.settle()
        }
        page.addText(sentenceCount: isLong ? 90 : 1)
        await page.settle()
        try #require(page.end > 200)
        #expect(page.view.contentOffset.y == page.top)
        await page.grow(sentenceCount: 3)
        #expect(abs(page.view.contentOffset.y - page.end) < 1)
    }

    /// The text has its height for landscape at first when the phone turns back, and fits on the screen with it.
    @Test("A page at its top is there again after the phone turns to landscape and back")
    func topStaysInTwoTurns() async throws {
        let page = try OpenedPage(sentenceCount: 70, isComplete: true)
        await page.settle()
        let size = page.view.bounds.size
        try #require(page.view.contentSize.height > size.height)
        try #require(page.top < -20)
        page.view.frame.size = CGSize(width: size.height, height: size.width)
        await page.settle()
        try #require(page.view.contentSize.height < size.height)
        page.view.frame.size = size
        await page.settle()
        #expect(page.view.contentOffset.y == page.top)
    }
}

/// A scroll view below the status bar with its texts in a stack, as an app builds it.
@MainActor
private final class OpenedPage {
    let view = DraggedScrollView()
    private let stack: UIStackView
    private let window: UIWindow

    /// The last text of the page, which is the one that grows.
    private var document: MarkdownDocument

    /// Creates the page and shows it.
    init(sentenceCount: Int, isComplete: Bool) throws {
        window = try makeWindow()
        document = MarkdownDocument(Self.sentences(sentenceCount), isComplete: isComplete)
        let text = MarkdownView()
        text.document = document
        stack = UIStackView(arrangedSubviews: [text])
        stack.axis = .vertical
        stack.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(stack)
        view.frame = window.bounds
        let page = UIViewController()
        page.additionalSafeAreaInsets.top = 40
        page.view.addSubview(view)
        window.rootViewController = page
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: view.contentLayoutGuide.topAnchor),
            stack.bottomAnchor.constraint(equalTo: view.contentLayoutGuide.bottomAnchor),
            stack.leadingAnchor.constraint(equalTo: view.contentLayoutGuide.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: view.contentLayoutGuide.trailingAnchor),
            stack.widthAnchor.constraint(equalTo: view.frameLayoutGuide.widthAnchor),
        ])
        window.isHidden = false
    }

    /// The offset of the scroll view at its top.
    var top: CGFloat {
        -view.adjustedContentInset.top
    }

    /// The offset of the scroll view at its end.
    var end: CGFloat {
        max(
            top,
            view.contentSize.height + view.adjustedContentInset.bottom - view.bounds.height
        )
    }

    /// Adds a view of the app below the text.
    func addView(height: CGFloat) {
        let other = UIView()
        other.heightAnchor.constraint(equalToConstant: height).isActive = true
        stack.addArrangedSubview(other)
    }

    /// Adds a text below everything else that can still grow.
    func addText(sentenceCount: Int) {
        document = MarkdownDocument(Self.sentences(sentenceCount), isComplete: false)
        let text = MarkdownView()
        text.document = document
        stack.addArrangedSubview(text)
    }

    /// Pulls the page down with a finger and lets it go back to its top.
    func drag() async throws {
        let recognizer = try #require(view.gestureRecognizers?.first { $0 is TouchDownRecognizer })
        view.isDragged = true
        recognizer.touchesBegan([], with: UIEvent())
        view.contentOffset.y = top - 40
        await settle()
        view.isDragged = false
        view.contentOffset.y = top
        await settle()
    }

    func grow(sentenceCount: Int) async {
        document.append(Self.sentences(sentenceCount))
        await settle()
    }

    /// Lets the text take its height, in several frames.
    func settle() async {
        for _ in 0..<6 {
            window.layoutIfNeeded()
            await document.storage?.layout.waitForLayout()
            await withCheckedContinuation { continuation in
                NextFrame.main.schedule { continuation.resume() }
            }
        }
        window.layoutIfNeeded()
    }

    private static func sentences(_ count: Int) -> String {
        String(repeating: "The gauge was clean at the visit. ", count: count)
    }
}

/// A scroll view that the test can touch.
private final class DraggedScrollView: UIScrollView {
    var isDragged = false

    override var isTracking: Bool { isDragged }
}
