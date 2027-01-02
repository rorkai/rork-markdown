import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown
@_spi(UIKit) @testable import RorkMarkdownScrollView

/// A finger at a place in a window.
final class Finger: UITouch {
    var place = CGPoint.zero
    var taps = 1
    var kind = TouchType.direct
    weak var target: UIView?

    override var type: TouchType {
        kind
    }

    override var view: UIView? {
        target
    }

    override var tapCount: Int {
        taps
    }

    override func location(in view: UIView?) -> CGPoint {
        view?.convert(place, from: nil) ?? place
    }
}

/// The two views with text that a reader can select.
private enum TextView: CaseIterable {
    case scrollView
    case markdownView
}

/// A view with a finger on a word of its text, and a text field that is the first responder.
@MainActor
private struct PressedText {
    let window: UIWindow
    let scrollView: UIScrollView
    let view: any TouchedTextView & UITextInteractionDelegate
    let field = UITextField(frame: CGRect(x: 0, y: 560, width: 360, height: 40))
    let finger = Finger()

    private let screen: ListScreen?
    private let hosted: HostedSurface?
    private let interaction = UITextInteraction(for: .nonEditable)

    /// Lands the finger on a character of a word.
    init(
        _ text: String,
        word: String,
        character: Int = 0,
        in kind: TextView = .scrollView
    ) async throws {
        switch kind {
        case .scrollView:
            let screen = try ListScreen(items: [ListScreen.text(0), text, ListScreen.text(2)])
            await screen.settle()
            self.screen = screen
            hosted = nil
            window = screen.window
            scrollView = screen.list
            view = screen.list
        case .markdownView:
            let hosted = try await HostedSurface(text: Self.document(text), isComplete: false)
            hosted.surface.allowsTextSelection = true
            await showFrames(2)
            self.hosted = hosted
            screen = nil
            window = hosted.window
            scrollView = hosted.scrollView
            view = hosted.surface
        }
        window.addSubview(field)
        try #require(field.becomeFirstResponder())
        finger.place = try place(of: word, character: character)
        land()
    }

    private static func document(_ text: String) -> String {
        ListScreen.text(0) + "\n\n" + text
    }

    var touch: TextTouch? {
        view.gestureRecognizers?.lazy.compactMap { $0 as? TextTouch }.first
    }

    var selectedText: String? {
        view.selectedTextRange.flatMap(view.text(in:))
    }

    /// Whether the position that a press finds is on the line below the finger.
    var findsTheTextBelow: Bool {
        get throws {
            let point = finger.location(in: view)
            let position = try #require(view.closestPosition(to: point))
            return abs(view.caretRect(for: position).midY - point.y) < 25
        }
    }

    /// Returns the place of a character of a word in the window.
    func place(of word: String, character: Int = 0) throws -> CGPoint {
        var position = view.beginningOfDocument
        while let end = view.position(from: position, offset: word.utf16.count),
            let range = view.textRange(from: position, to: end), view.text(in: range) != word
        {
            position = try #require(view.position(from: position, offset: 1))
        }
        let start = try #require(view.position(from: position, offset: character))
        let caret = view.caretRect(for: start)
        return view.convert(CGPoint(x: caret.midX + 3, y: caret.midY), to: nil)
    }

    /// Changes the text of the view, or that of the second item of a list.
    func change(_ text: String, to newText: String) async {
        if let screen {
            screen.documents[1]?.append(String(newText.dropFirst(text.count)))
            await screen.settle()
        } else {
            await hosted?.update(text: Self.document(newText), isComplete: false)
        }
    }

    func turnSelectionOff() {
        screen?.list.isSelectable = false
        hosted?.surface.allowsTextSelection = false
    }

    func land() {
        touch?.touchesBegan([finger], with: UIEvent())
    }

    func beginSelecting() {
        view.interactionWillBegin?(interaction)
    }

    func endSelecting() {
        view.interactionDidEnd?(interaction)
    }

    var canBeginSelecting: Bool {
        view.interactionShouldBegin?(interaction, at: finger.location(in: view)) == true
    }

    /// Selects the word below the finger as UIKit does.
    func selectWord() throws {
        let point = finger.location(in: view)
        view.selectedTextRange = try RorkMarkdownTests.word(atPress: point, in: view)
    }

    /// Returns the word that UIKit selects for the finger, or for one that moved to the side.
    func word(movedBy distance: CGFloat = 0) throws -> String? {
        let place = CGPoint(x: finger.place.x + distance, y: finger.place.y)
        let word = try RorkMarkdownTests.word(atPress: view.convert(place, from: nil), in: view)
        return view.text(in: word)
    }
}

/// A text field that says it has the focus, and counts how often someone asks.
private final class CountingField: UITextField {
    var looks = 0

    override var isFirstResponder: Bool {
        looks += 1
        return true
    }
}

/// The tests of views with a finger on their text.
///
/// They run one at a time, because each has a text field with the focus, and the windows of all
/// tests are in one scene. A press would wait for the text field of another test.
@Suite(.serialized)
@MainActor
struct TextTouchTests {
    @Test(
        "A press selects the word that the finger landed on, wherever the text moves after that",
        arguments: TextView.allCases
    )
    private func pressSelectsTheWordOfTheFinger(in view: TextView) async throws {
        let table = "| a | b |\n| --- | --- |\n| c | rain gauge |"
        let pressed = try await PressedText(table, word: "rain", in: view)
        #expect(try pressed.word() == "rain")
        #expect(try pressed.word(movedBy: 40) == "gauge")

        pressed.scrollView.contentOffset.y += 90
        #expect(try pressed.word() == "rain")
        #expect(try pressed.word(movedBy: 40) == "gauge")

        pressed.scrollView.transform = CGAffineTransform(scaleX: 2, y: 2)
        #expect(try pressed.word(movedBy: 40) == "rain")
        #expect(try pressed.word(movedBy: 80) == "gauge")
        pressed.scrollView.transform = .identity

        let earlier = try pressed.place(of: "rain")
        await pressed.change(table, to: table + "\n| a longer first cell | d |")
        #expect(try pressed.place(of: "rain").x > earlier.x + 60)
        #expect(try pressed.word() == "rain")
        #expect(try pressed.word(movedBy: 40) == "gauge")
    }

    @Test(
        "A press on text begins although a link moved below the finger",
        arguments: TextView.allCases
    )
    private func pressOnTextBeginsAboveALink(in view: TextView) async throws {
        let text = "rain gauge\n\n[Link](https://example.com)"
        let pressed = try await PressedText(text, word: "rain", in: view)
        let link = try pressed.place(of: "Link")
        pressed.scrollView.contentOffset.y += link.y - pressed.finger.place.y
        #expect(pressed.canBeginSelecting)
        pressed.land()
        #expect(!pressed.canBeginSelecting)
    }

    @Test(
        "The second tap of a double tap selects the word of the first one, and a new touch its own"
    )
    func doubleTapSelectsTheWordOfTheFirstTap() async throws {
        let pressed = try await PressedText("One\n\ntwo\n\nthree\n\nfour\n\nfive", word: "four")
        pressed.scrollView.contentOffset.y -= 30
        pressed.finger.taps = 2
        pressed.land()
        #expect(try pressed.word() == "four")
        pressed.finger.taps = 1
        pressed.land()
        #expect(try pressed.word() != "four")
    }

    @Test(
        "A press selects the text below the finger once the text that it landed on is another one",
        arguments: TextView.allCases
    )
    private func pressOnChangedTextSelectsTheTextBelow(in view: TextView) async throws {
        let pressed = try await PressedText("One b&am", word: "b&am", character: 3, in: view)
        pressed.scrollView.contentOffset.y -= 60
        #expect(try !pressed.findsTheTextBelow)
        await pressed.change("One b&am", to: "One b&amp; c")
        #expect(try pressed.findsTheTextBelow)
    }

    @Test("A press selects the text below the finger once its item shows another document")
    func pressOnReplacedDocumentSelectsTheTextBelow() async throws {
        let pressed = try await PressedText("One two", word: "two")
        let list = try #require(pressed.view as? MarkdownScrollView)
        let texts = [ListScreen.text(0), "Six ten", ListScreen.text(2)]
        list.apply(texts.enumerated().map { .init(id: $0, document: MarkdownDocument($1)) })
        pressed.window.layoutIfNeeded()
        pressed.scrollView.contentOffset.y -= 60
        #expect(try pressed.findsTheTextBelow)
    }

    @Test("A finger on a handle of the selection means the text below it")
    func handleMovesToTheTextBelow() async throws {
        let pressed = try await PressedText("One two", word: "two", in: .markdownView)
        try pressed.selectWord()
        pressed.land()
        pressed.scrollView.contentOffset.y -= 60
        #expect(try pressed.findsTheTextBelow)
    }

    @Test(
        "A text field keeps the keyboard until the gesture ends that selects text",
        arguments: TextView.allCases
    )
    private func fieldKeepsTheKeyboardDuringAPress(in view: TextView) async throws {
        let pressed = try await PressedText("One two", word: "two", in: view)
        pressed.beginSelecting()
        #expect(pressed.view.isFirstResponder)
        try pressed.selectWord()
        #expect(pressed.field.isFirstResponder)
        pressed.endSelecting()
        #expect(pressed.field.isFirstResponder)
        #expect(pressed.view.isFirstResponder)
        try pressed.selectWord()
        #expect(!pressed.field.isFirstResponder)
        #expect(pressed.view.isFirstResponder)
        #expect(pressed.selectedText == "two")
    }

    @Test(
        "A press makes a view the first responder at once if none or only another of the library is"
    )
    func pressTakesTheFocusAtOnce() async throws {
        let pressed = try await PressedText("One two", word: "two")
        pressed.field.resignFirstResponder()
        pressed.beginSelecting()
        #expect(pressed.view.isFirstResponder)
        #expect(pressed.touch?.waitsForFirstResponder == false)

        let other = MarkdownScrollView(frame: pressed.view.frame)
        other.isSelectable = true
        pressed.window.addSubview(other)
        other.interactionWillBegin(UITextInteraction(for: .nonEditable))
        #expect(!pressed.view.isFirstResponder)
        #expect(other.textTouch?.waitsForFirstResponder == false)
    }

    @Test("A press looks once at a text field with the focus that lies deep in other views")
    func pressLooksOnceAtADeepTextField() async throws {
        let pressed = try await PressedText("One two", word: "two")
        #expect(pressed.field.resignFirstResponder())
        let field = CountingField()
        var outermost: UIView = field
        for _ in 0..<12 {
            let view = UIView()
            view.addSubview(outermost)
            outermost = view
        }
        pressed.window.addSubview(outermost)
        field.looks = 0
        pressed.beginSelecting()
        #expect(field.looks == 1)
        #expect(pressed.touch?.waitsForFirstResponder == true)
    }

    @Test(
        "A view says that it is the first responder only while it is or a press goes on",
        arguments: TextView.allCases
    )
    private func viewTellsWhetherItIsTheFirstResponder(in view: TextView) async throws {
        let canceled = try await PressedText("One two", word: "two", in: view)
        canceled.beginSelecting()
        canceled.endSelecting()
        await Task.yield()
        #expect(!canceled.view.isFirstResponder)
        #expect(canceled.field.isFirstResponder)
        canceled.beginSelecting()
        let start = canceled.view.beginningOfDocument
        canceled.view.selectedTextRange = canceled.view.textRange(from: start, to: start)
        canceled.endSelecting()
        await Task.yield()
        #expect(canceled.field.isFirstResponder)
        canceled.beginSelecting()
        try canceled.selectWord()
        canceled.endSelecting()
        await Task.yield()
        #expect(canceled.view.isFirstResponder)
        #expect(!canceled.field.isFirstResponder)

        let removed = try await PressedText("One two", word: "two", in: view)
        removed.beginSelecting()
        try removed.selectWord()
        let superview = removed.view.superview
        removed.view.removeFromSuperview()
        #expect(!removed.view.isFirstResponder)
        superview?.addSubview(removed.view)
        #expect(!removed.view.isFirstResponder)
        #expect(removed.view.selectedTextRange == nil)
        #expect(removed.field.isFirstResponder)

        let unselectable = try await PressedText("One two", word: "two", in: view)
        unselectable.beginSelecting()
        unselectable.turnSelectionOff()
        #expect(!unselectable.view.isFirstResponder)
        #expect(unselectable.field.isFirstResponder)

        let resigned = try await PressedText("One two", word: "two", in: view)
        resigned.beginSelecting()
        resigned.window.endEditing(true)
        #expect(!resigned.view.isFirstResponder)
        #expect(!resigned.field.isFirstResponder)
    }

    @Test(
        "A finger that lands leaves the gestures of links, boxes, cards and the scroll as they are",
        arguments: TextView.allCases
    )
    private func touchLeavesOtherGesturesAlone(in view: TextView) async throws {
        let text = "[Link](https://example.com)\n\n- [ ] Task\n\n```\ncode\n```"
        let pressed = try await PressedText(text, word: "Link", in: view)
        let touch = try #require(pressed.touch)
        #expect(
            !touch.cancelsTouchesInView && !touch.delaysTouchesBegan && !touch.delaysTouchesEnded
        )
        let views = [pressed.scrollView, pressed.view] + pressed.view.subviews
        let others = views.flatMap { $0.gestureRecognizers ?? [] }.filter { $0 !== touch }
        #expect(others.contains { $0 is UITapGestureRecognizer })
        #expect(others.contains(pressed.scrollView.panGestureRecognizer))
        #expect(others.allSatisfy { !touch.canPrevent($0) && !touch.canBePrevented(by: $0) })
    }

    @Test(
        "A touch on a view over the text does not ask the gestures that select text",
        arguments: TextView.allCases
    )
    private func touchOnAnotherViewLeavesTextGesturesOut(in view: TextView) async throws {
        let pressed = try await PressedText("One two", word: "two", in: view)
        let gestures = (pressed.view.gestureRecognizers ?? []).filter {
            $0.delegate is UITextInteraction
        }
        try #require(!gestures.isEmpty)
        func takePart() -> Set<Bool> {
            let point = pressed.finger.location(in: pressed.view)
            _ = pressed.view.hitTest(point, with: Click(.primary, keys: []))
            return Set(gestures.map(\.isEnabled))
        }
        #expect(takePart() == [true])

        let cover = UIView(frame: pressed.view.bounds)
        pressed.view.addSubview(cover)
        pressed.finger.target = cover
        for gesture in gestures {
            let takes = gesture.delegate?.gestureRecognizer?(gesture, shouldReceive: pressed.finger)
            #expect(takes == false)
        }
        #expect(takePart() == [false])
        await withCheckedContinuation { continuation in
            DispatchQueue.main.async { continuation.resume() }
        }
        #expect(Set(gestures.map(\.isEnabled)) == [true])

        try pressed.selectWord()
        #expect(takePart() == [true])
    }
}

@MainActor
@Test(
    "A tap opens the link that the finger landed on, unless the text no longer has it",
    arguments: [
        ("[Other](/second)\n\n[Address](/first)", ["/first"]),
        ("[Address](/first) and more", ["/first"]),
        ("[Address](/second)", []),
        ("Address /first", []),
    ]
)
private func tapOpensTheLinkUnderTheLanding(newText: String, expected: [String]) async throws {
    let hosted = try await HostedSurface(text: "[Address](/first)", isComplete: false)
    var opened: [String] = []
    hosted.surface.onOpenLink = { opened.append($0) }
    let finger = Finger()
    finger.place = hosted.surface.convert(CGPoint(x: 5, y: 10), to: nil)
    let tap = try #require(
        hosted.surface.gestureRecognizers?.first { $0 is UITapGestureRecognizer }
    )
    #expect(hosted.surface.gestureRecognizer(tap, shouldReceive: finger))
    await hosted.update(text: newText, isComplete: false)
    #expect(hosted.surface.gestureRecognizerShouldBegin(tap))
    hosted.surface.didTap()
    hosted.surface.didTap()
    #expect(opened == expected)

    finger.place = hosted.surface.convert(CGPoint(x: 300, y: 10), to: nil)
    #expect(hosted.surface.gestureRecognizer(tap, shouldReceive: finger))
    #expect(!hosted.surface.gestureRecognizerShouldBegin(tap))
}

@MainActor
@Test("A tap opens a link close beside it, but not from a view of the app or with selected text")
private func tapBesideALinkOpensIt() async throws {
    let hosted = try await HostedSurface(text: "[Address](/first) and more", isComplete: true)
    let surface = hosted.surface
    let tap = try #require(surface.gestureRecognizers?.first { $0 is UITapGestureRecognizer })
    let link = try #require(surface.layout?.allFragments().first?.layout.links.first?.frames.first)
    let finger = Finger()
    finger.target = surface
    let opensLink = { (distance: CGFloat) in
        let point = CGPoint(x: link.maxX + distance, y: link.midY)
        finger.place = surface.convert(point, to: nil)
        _ = surface.gestureRecognizer(tap, shouldReceive: finger)
        return surface.gestureRecognizerShouldBegin(tap)
    }
    #expect(!opensLink(4))
    surface.onOpenLink = { _ in }
    #expect(opensLink(4))
    #expect(!opensLink(6))

    finger.kind = .indirectPointer
    #expect(!opensLink(4))
    finger.kind = .direct

    surface.selectedTextRange = surface.textRange(
        from: surface.beginningOfDocument,
        to: surface.endOfDocument
    )
    #expect(!opensLink(4))
    surface.selectedTextRange = nil
    #expect(opensLink(4))

    let image = UIView()
    surface.addSubview(image)
    finger.target = image
    #expect(!opensLink(4))
}

@MainActor
@Test("A tap beside a link waits for a double tap, and a tap on the link does not")
private func tapBesideALinkWaitsForADoubleTap() async throws {
    let hosted = try await HostedSurface(text: "[Address](/first) and more", isComplete: true)
    let surface = hosted.surface
    surface.onOpenLink = { _ in }
    surface.allowsTextSelection = true
    let tap = try #require(surface.gestureRecognizers?.first { $0 is UITapGestureRecognizer })
    let gestures = try #require(surface.textInteraction?.gesturesForFailureRequirements)
    let taps = gestures.compactMap { $0 as? UITapGestureRecognizer }
    let singleTap = try #require(taps.first { $0.numberOfTapsRequired == 1 })
    let doubleTap = try #require(taps.first { $0.numberOfTapsRequired == 2 })
    let link = try #require(surface.layout?.allFragments().first?.layout.links.first?.frames.first)
    let finger = Finger()
    finger.target = surface
    for (x, waits) in [(link.maxX + 4, true), (link.midX, false)] {
        finger.place = surface.convert(CGPoint(x: x, y: link.midY), to: nil)
        _ = surface.gestureRecognizer(tap, shouldReceive: finger)
        #expect(surface.gestureRecognizer(tap, shouldRequireFailureOf: doubleTap) == waits)
        #expect(!surface.gestureRecognizer(tap, shouldRequireFailureOf: singleTap))
    }
}
