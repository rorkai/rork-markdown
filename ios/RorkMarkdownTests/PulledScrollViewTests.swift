import Testing
import UIKit

@testable import RorkMarkdown

@MainActor
@Test("A reply that grows during a pull past the end moves with the bounce and is followed again")
func replyIsFollowedAgainAfterAPullPastTheEnd() async throws {
    let chat = try await PulledChat()
    let end = chat.end
    chat.touchDown()
    chat.scrollView.contentOffset.y = end + 150
    await chat.stream(paragraphs: 21)
    let distance = end + 150 - chat.end
    try #require(chat.end > end && distance > 0)
    #expect(chat.scrollView.contentOffset.y == end + 150)

    chat.lift(decelerates: true)
    #expect(chat.scrollView.contentOffset.y == end + 150)
    chat.scrollView.contentOffset.y -= distance / 2
    await chat.stream(paragraphs: 30)
    #expect(abs(chat.scrollView.contentOffset.y - chat.end - distance / 2) < 0.5)

    chat.scrollView.contentOffset.y = chat.end
    chat.scrollView.isBouncing = false
    await chat.stream(paragraphs: 40)
    #expect(chat.scrollView.contentOffset.y == chat.end)
}

@MainActor
@Test(
    "A reader at the end returns there when the finger lifts after the reply outgrew the pull",
    arguments: [0, 100] as [CGFloat]
)
func liftedFingerReturnsToTheEndOfAReplyThatOutgrewThePull(pull: CGFloat) async throws {
    let chat = try await PulledChat()
    let end = chat.end
    chat.touchDown()
    chat.scrollView.contentOffset.y = end + pull
    await chat.stream(paragraphs: 40)
    try #require(chat.end > end + pull)
    #expect(chat.scrollView.contentOffset.y == end + pull)

    chat.lift(decelerates: false)
    #expect(chat.scrollView.contentOffset.y == chat.end)
}

@MainActor
@Test("A tap between the growth of the content and the scroll to its end does not end following")
func tapBeforeTheScrollToTheEndKeepsFollowing() async throws {
    let chat = try await PulledChat()
    let end = chat.end
    await chat.stream(paragraphs: 40, scrolls: false)
    try #require(chat.end > end)
    #expect(chat.scrollView.contentOffset.y == end)

    chat.touchDown()
    chat.lift(decelerates: false)
    #expect(chat.scrollView.contentOffset.y == chat.end)
}

@MainActor
@Test("A list that shows its new end for a moment under a finger does not end following")
func listThatShowsItsNewEndUnderAFingerIsStillFollowed() async throws {
    let chat = try await PulledChat()
    let end = chat.end
    chat.touchDown()
    chat.scrollView.contentOffset.y = end + 4
    await chat.stream(paragraphs: 40, showsNewEnd: true)
    try #require(chat.end > end + 5)
    #expect(chat.scrollView.contentOffset.y == end + 4)
    chat.scrollView.contentOffset.y = end + 5

    chat.lift(decelerates: false)
    #expect(chat.scrollView.contentOffset.y == chat.end)
}

@MainActor
@Test("A bounce ends at the new end if the list moved there itself")
func bounceOfAListEndsWhereItMoved() async throws {
    let chat = try await PulledChat()
    let end = chat.end
    chat.touchDown()
    chat.scrollView.contentOffset.y = end + 80
    chat.lift(decelerates: true)
    await chat.stream(paragraphs: 21, showsNewEnd: true)

    #expect(chat.end > end && chat.end < end + 80)
    #expect(chat.scrollView.contentOffset.y == chat.end)
}

@MainActor
@Test("A bounce ends at the new end even if it moves on before the reply's view scrolls")
func bounceThatMovesOnAfterTheListMovedEndsAtTheEnd() async throws {
    let chat = try await PulledChat()
    let end = chat.end
    chat.touchDown()
    chat.scrollView.contentOffset.y = end + 80
    chat.lift(decelerates: true)
    await chat.stream(paragraphs: 21, showsNewEnd: true, scrolls: false)
    chat.scrollView.contentOffset.y = chat.end + 30
    chat.scrollView.layoutIfNeeded()

    #expect(!chat.scrollView.isBouncing)
    #expect(chat.scrollView.contentOffset.y == chat.end)
}

@MainActor
@Test("A flick away from the end goes on after a bounce whose list moved to its new end")
func flickAfterABounceThatMovedToTheEndGoesOn() async throws {
    let chat = try await PulledChat()
    let end = chat.end
    chat.touchDown()
    chat.scrollView.contentOffset.y = end + 80
    chat.lift(decelerates: true)
    await chat.stream(paragraphs: 21, showsNewEnd: true, scrolls: false)

    chat.touchDown()
    chat.scrollView.contentOffset.y = end - 40
    chat.lift(decelerates: true)
    #expect(chat.scrollView.isBouncing)
    #expect(chat.scrollView.contentOffset.y == end - 40)
}

@MainActor
@Test("A reader who drags above the end after a pull past it stays there while the reply grows")
func readerWhoDragsAboveTheEndAfterAPullStaysThere() async throws {
    let chat = try await PulledChat()
    let end = chat.end
    chat.touchDown()
    chat.scrollView.contentOffset.y = end + 100
    await chat.stream(paragraphs: 21)
    chat.scrollView.contentOffset.y = end - 40
    chat.lift(decelerates: false)
    await chat.stream(paragraphs: 40)

    #expect(chat.scrollView.contentOffset.y == end - 40)
}

@MainActor
@Test("A reader who flicks up after the reply outgrew the pull leaves the end")
func readerWhoFlicksUpAfterTheReplyOutgrewThePullLeavesTheEnd() async throws {
    let chat = try await PulledChat()
    let end = chat.end
    chat.touchDown()
    chat.scrollView.contentOffset.y = end + 100
    await chat.stream(paragraphs: 40)
    try #require(chat.end > end + 100)
    chat.lift(decelerates: true)
    #expect(chat.scrollView.contentOffset.y == end + 100)
    chat.scrollView.contentOffset.y = end + 80
    await chat.stream(paragraphs: 50)

    #expect(chat.scrollView.contentOffset.y == end + 80)
}

extension SelectionTests {
    @Test("A reader still follows the end after a selection during which nothing changed")
    func selectionWithoutAChangeKeepsFollowing() async throws {
        let chat = try await PulledChat()
        chat.touchDown()
        try chat.selectText()
        chat.lift(decelerates: false)
        chat.clearSelection()
        await chat.stream(paragraphs: 40)

        #expect(chat.scrollView.contentOffset.y == chat.end)
    }
}

/// A scroll view that counts as touched or as bouncing while a test says so, because a test cannot
/// make a touch.
private final class PulledScrollView: UIScrollView {
    var isTouched = false
    var isBouncing = false

    override var isTracking: Bool { isTouched }
    override var isDecelerating: Bool { isBouncing }

    override func stopScrollingAndZooming() {
        super.stopScrollingAndZooming()
        isBouncing = false
    }
}

/// A scroll view at the end of a streaming reply that is taller than it.
@MainActor
private struct PulledChat {
    let scrollView = PulledScrollView(frame: CGRect(x: 0, y: 0, width: 320, height: 480))
    private let window: UIWindow
    private let touch = UITouch()
    private let document = ReplyDocument(width: 320, style: TextSize.standard.style)
    private let surface = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: 320, height: 1))

    init() async throws {
        window = try makeWindow()
        scrollView.contentInsetAdjustmentBehavior = .never
        surface.keepsVisibleContentInPlace = true
        surface.allowsTextSelection = true
        surface.reply = document.layout
        scrollView.addSubview(surface)
        window.addSubview(scrollView)
        window.isHidden = false
        await stream(paragraphs: 20)
        try #require(end > 0)
        scrollView.contentOffset.y = end
    }

    /// The largest content offset at which the scroll view rests.
    var end: CGFloat {
        scrollView.contentSize.height - scrollView.bounds.height
    }

    /// Changes the reply to a number of short paragraphs and gives the view the reply's height.
    ///
    /// With `showsNewEnd`, the scroll view goes to its new end while its content size changes, as a
    /// SwiftUI `List` at its end does. Without `scrolls`, the view does not get the layout pass in
    /// which it scrolls.
    func stream(
        paragraphs count: Int,
        showsNewEnd: Bool = false,
        scrolls: Bool = true
    ) async {
        let text = (0..<count).map { "Paragraph \($0)" }.joined(separator: "\n\n")
        document.update(text: text, isComplete: false)
        await document.layout.laidOut()
        surface.frame.size.height = surface.intrinsicContentSize.height
        resizeContent(showsNewEnd: showsNewEnd)
        if scrolls {
            surface.layoutIfNeeded()
        }
    }

    private func resizeContent(showsNewEnd: Bool) {
        scrollView.willChangeValue(for: \.contentSize)
        if showsNewEnd {
            scrollView.contentOffset.y = surface.frame.height - scrollView.bounds.height
        }
        scrollView.contentSize = surface.frame.size
        scrollView.didChangeValue(for: \.contentSize)
    }

    /// Starts a touch that lands in the scroll view and stays there.
    ///
    /// The recognizer hears of it before the scroll view tracks it.
    func touchDown() {
        for case let recognizer as TouchDownRecognizer in scrollView.gestureRecognizers ?? [] {
            recognizer.touchesBegan([touch], with: UIEvent())
        }
        scrollView.isTouched = true
    }

    /// Selects the first characters of the reply.
    func selectText() throws {
        let start = try #require(document.layout.textStart)
        surface.selection = (start, ReplyTextPosition(unit: start.unit, offset: 5))
    }

    func clearSelection() {
        surface.selection = nil
        surface.layoutIfNeeded()
    }

    /// Ends the touch, after which the scroll view comes to rest or decelerates.
    func lift(decelerates: Bool) {
        for case let recognizer as TouchDownRecognizer in scrollView.gestureRecognizers ?? [] {
            recognizer.touchesEnded([touch], with: UIEvent())
        }
        scrollView.isTouched = false
        scrollView.isBouncing = decelerates
        surface.layoutIfNeeded()
    }
}
