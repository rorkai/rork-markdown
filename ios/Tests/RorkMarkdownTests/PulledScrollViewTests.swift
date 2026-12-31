import Testing
import UIKit

@testable import RorkMarkdown

@MainActor
@Test(
    "A document that grows during a pull past the end moves with the bounce and is followed again"
)
func documentIsFollowedAgainAfterAPullPastTheEnd() async throws {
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
    "A reader at the end returns there when the finger lifts after the document outgrew the pull",
    arguments: [0, 100] as [CGFloat]
)
func liftedFingerReturnsToTheEndOfADocumentThatOutgrewThePull(pull: CGFloat) async throws {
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
@Test("A bounce ends at the new end even if it moves on before the document's view scrolls")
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
@Test("A reader who drags above the end after a pull past it stays there while the document grows")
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
@Test("A reader who flicks up after the document outgrew the pull leaves the end")
func readerWhoFlicksUpAfterTheDocumentOutgrewThePullLeavesTheEnd() async throws {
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

@MainActor
@Test("A reader at the end stays there when the app adds content below a finished document")
func readerAtTheEndSeesWhatTheAppAddsBelowADocument() async throws {
    let chat = try await PulledChat()
    await chat.stream(paragraphs: 40)
    let end = chat.end
    chat.addContentBelow(50)

    #expect(chat.scrollView.contentOffset.y == end + 50)
}

@MainActor
@Test("A reader above the end stays there when the app adds content below a finished document")
func readerAboveTheEndStaysThereWhenTheAppAddsContent() async throws {
    let chat = try await PulledChat()
    await chat.stream(paragraphs: 40)
    let offset = chat.end - 30
    chat.scrollView.contentOffset.y = offset
    chat.addContentBelow(50)

    #expect(chat.scrollView.contentOffset.y == offset)
}

@MainActor
@Test("Content that opens after a tap leaves a reader at the end where they are")
func contentThatOpensAfterATapDoesNotScroll() async throws {
    let chat = try await PulledChat()
    await chat.stream(paragraphs: 40)
    let end = chat.end
    chat.touchDown()
    chat.lift(decelerates: false)
    await chat.layoutAgain()
    chat.addContentBelow(50)

    #expect(chat.scrollView.contentOffset.y == end)
}

@MainActor
@Test("A text that is laid out again at the same height leaves a reader above content that loaded")
func textThatIsLaidOutAgainDoesNotScrollToLoadedContent() async throws {
    let chat = try await PulledChat()
    await chat.stream(paragraphs: 40)
    let end = chat.end
    chat.touchDown()
    chat.lift(decelerates: false)
    chat.addContentBelow(50, scrolls: false)
    await chat.layoutAgain()

    #expect(chat.scrollView.contentOffset.y == end)
}

@MainActor
@Test("Content that loads below a text that has not changed leaves the reader where they are")
func contentBelowATextThatHasNotChangedDoesNotScroll() async throws {
    let chat = try await PulledChat()
    let end = chat.end
    chat.addContentBelow(50)

    #expect(chat.scrollView.contentOffset.y == end)
}

@MainActor
@Test("Content that gets taller while the phone turns keeps a reader at the end there")
func contentThatGrowsInATurnKeepsTheReaderAtTheEnd() async throws {
    let chat = try await PulledChat()
    chat.touchDown()
    chat.lift(decelerates: false)
    chat.scrollView.frame.size.width = 400
    chat.layoutSurface()
    chat.addContentBelow(50)

    #expect(chat.scrollView.contentOffset.y == chat.end)
}

@MainActor
@Test("A scroll of the app away from the end counts after the content got wider as a text grew")
func scrollAwayFromTheEndOfWiderContentIsNotUndone() async throws {
    let chat = try await PulledChat()
    await chat.stream(paragraphs: 30)
    chat.scrollView.contentSize.width += 40
    chat.scrollView.contentOffset.y = chat.end - 200
    let offset = chat.scrollView.contentOffset.y
    await chat.stream(paragraphs: 40)

    #expect(chat.scrollView.contentOffset.y == offset)
}

@MainActor
@Test("A scroll of the app to the end counts after the content got wider as a text grew")
func scrollToTheEndOfWiderContentIsFollowed() async throws {
    let chat = try await PulledChat()
    chat.scrollView.contentOffset.y = chat.end - 200
    await chat.stream(paragraphs: 30)
    chat.scrollView.contentSize.width += 40
    chat.scrollView.contentOffset.y = chat.end
    await chat.stream(paragraphs: 40)

    #expect(chat.scrollView.contentOffset.y == chat.end)
}

@MainActor
@Test("A reader just above the end stays there if UIKit moves them to the end as the phone turns")
func readerWhomUIKitMovesToTheEndInATurnStaysAboveIt() async throws {
    let chat = try await PulledChat()
    await chat.stream(paragraphs: 30)
    let offset = chat.end - 10
    chat.scrollView.contentOffset.y = offset
    chat.scrollView.contentSize.width += 40
    chat.scrollView.contentInset.bottom = -20
    chat.scrollView.contentOffset.y = chat.end - 20
    chat.scrollView.frame.size.width += 40
    chat.layoutSurface()
    await chat.stream(paragraphs: 40)

    #expect(chat.scrollView.contentOffset.y == offset)
}

@MainActor
@Test("A finger that lifts after the content got wider and taller than its drag keeps following")
func liftedFingerReturnsToTheEndOfWiderContent() async throws {
    let chat = try await PulledChat()
    let end = chat.end
    chat.touchDown()
    await chat.stream(paragraphs: 40, scrolls: false)
    chat.scrollView.contentSize.width += 40
    chat.scrollView.contentOffset.y = end + 50
    chat.lift(decelerates: false)

    #expect(chat.scrollView.contentOffset.y == chat.end)
}

@MainActor
@Test("Content that loads below a text that replaced another leaves the reader where they are")
func contentBelowATextThatReplacedAnotherDoesNotScroll() async throws {
    let chat = try await PulledChat()
    await chat.stream(paragraphs: 40, of: "Line")
    chat.scrollView.contentOffset.y = chat.end
    let end = chat.end
    chat.addContentBelow(50)

    #expect(chat.scrollView.contentOffset.y == end)
}

@MainActor
@Test("An animated scroll that the app starts as it adds content below a document goes on")
func appScrollsAsItAddsContentBelowADocument() async throws {
    let chat = try await PulledChat()
    await chat.stream(paragraphs: 40)
    chat.addContentBelow(50, scrolls: false)
    chat.scrollView.setContentOffset(.zero, animated: true)
    try #require(chat.scrollView.isScrollAnimating)
    chat.layoutSurface()

    #expect(chat.scrollView.isScrollAnimating)
    #expect(chat.scrollView.contentOffset.y < chat.end - 1)
}

@MainActor
@Test("Views stop following content whose height shrinks again as soon as they scroll to its end")
func contentWithAnEstimatedHeightIsNotFollowedForEver() async throws {
    let chat = try await PulledChat()
    await chat.stream(paragraphs: 40)
    let end = chat.end
    chat.addContentBelow(1_000)
    try #require(chat.scrollView.contentOffset.y == end + 1_000)
    chat.addContentBelow(-1_000)
    let offset = chat.scrollView.contentOffset.y
    chat.addContentBelow(1_000)
    #expect(chat.scrollView.contentOffset.y == offset)

    chat.scrollView.contentOffset.y = chat.end
    await chat.stream(paragraphs: 41)
    chat.addContentBelow(50)
    #expect(chat.scrollView.contentOffset.y == chat.end)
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

/// A scroll view at the end of a streaming document that is taller than it.
@MainActor
private struct PulledChat {
    let scrollView = PulledScrollView(frame: CGRect(x: 0, y: 0, width: 320, height: 480))
    private let window: UIWindow
    private let touch = UITouch()
    private let document = DocumentStorage(width: 320, style: TextSize.standard.style)
    private let surface = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: 320, height: 1))

    init() async throws {
        window = try makeWindow()
        scrollView.contentInsetAdjustmentBehavior = .never
        surface.keepsVisibleContentInPlace = true
        surface.allowsTextSelection = true
        surface.layout = document.layout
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

    /// Changes the document to a number of short paragraphs and gives the view the document's
    /// height.
    ///
    /// Another `name` at the start of the paragraphs replaces the text that the document had.
    ///
    /// With `showsNewEnd`, the scroll view goes to its new end while its content size changes, as a
    /// SwiftUI `List` at its end does. Without `scrolls`, the view does not get the layout pass in
    /// which it scrolls.
    func stream(
        paragraphs count: Int,
        of name: String = "Paragraph",
        showsNewEnd: Bool = false,
        scrolls: Bool = true
    ) async {
        let text = (0..<count).map { "\(name) \($0)" }.joined(separator: "\n\n")
        document.update(text: text, isComplete: false)
        await document.layout.waitForLayout()
        surface.frame.size.height = surface.intrinsicContentSize.height
        resizeContent(showsNewEnd: showsNewEnd)
        if scrolls {
            surface.layoutIfNeeded()
        }
    }

    /// Makes the content taller below the document, as an app does with a row of buttons.
    ///
    /// Without `scrolls`, the document's view does not get the layout pass in which it scrolls.
    func addContentBelow(_ height: CGFloat, scrolls: Bool = true) {
        scrollView.contentSize.height += height
        if scrolls {
            layoutSurface()
        }
    }

    /// Lays out the same text of the document again, as a change of its style does.
    func layoutAgain() async {
        document.layout.setStyle(TextSize.standard.style)
        await document.layout.waitForLayout()
        surface.layoutIfNeeded()
    }

    /// Gives the document's view a layout pass.
    func layoutSurface() {
        surface.layoutIfNeeded()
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

    /// Selects the first characters of the document.
    func selectText() throws {
        let start = try #require(document.layout.textStart)
        surface.selection = (start, DocumentTextPosition(fragment: start.fragment, offset: 5))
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
