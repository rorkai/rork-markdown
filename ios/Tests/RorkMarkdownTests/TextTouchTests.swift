import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown

/// A finger at a place in a window.
private final class Finger: UITouch {
    var place = CGPoint.zero
    var taps = 1

    override var tapCount: Int {
        taps
    }

    override func location(in view: UIView?) -> CGPoint {
        view?.convert(place, from: nil) ?? place
    }
}

/// A list with a finger on a word of its second item, and a text field that is the first responder.
@MainActor
private struct PressedList {
    let screen: ListScreen
    let field = UITextField(frame: CGRect(x: 0, y: 560, width: 360, height: 40))
    let finger = Finger()
    let interaction = UITextInteraction(for: .nonEditable)

    init(_ text: String, word: String) async throws {
        screen = try ListScreen(items: [ListScreen.text(0), text, ListScreen.text(2)])
        screen.window.addSubview(field)
        try #require(field.becomeFirstResponder())
        await screen.settle()
        finger.place = try place(of: word)
        land()
    }

    var list: MarkdownScrollView {
        screen.list
    }

    /// Whether UIKit sends what the reader types to the text field.
    var typesInField: Bool {
        field.isFirstResponder
    }

    /// Returns the center of the first character of a word in the window.
    func place(of word: String) throws -> CGPoint {
        var position = try screen.position(0, in: 1)
        while let end = list.position(from: position, offset: word.utf16.count),
            let range = list.textRange(from: position, to: end), list.text(in: range) != word
        {
            position = try #require(list.position(from: position, offset: 1))
        }
        let caret = list.caretRect(for: position)
        return list.convert(CGPoint(x: caret.midX + 3, y: caret.midY), to: nil)
    }

    func land() {
        list.textTouch?.touchesBegan([finger], with: UIEvent())
    }

    /// Returns the word that UIKit selects for the finger, or for one that moved to the side.
    func word(movedBy distance: CGFloat = 0) throws -> String? {
        let place = CGPoint(x: finger.place.x + distance, y: finger.place.y)
        let word = try RorkMarkdownTests.word(atPress: list.convert(place, from: nil), in: list)
        return list.text(in: word)
    }

    /// Whether a press finds the text that is below the finger now.
    var selectsTheTextBelow: Bool {
        get throws {
            let point = finger.location(in: list)
            let below = try #require(list.position(closestTo: point))
            let found = try #require(list.closestPosition(to: point))
            return list.compare(below, to: found) == .orderedSame
        }
    }

    func beginSelecting() {
        list.interactionWillBegin(interaction)
    }
}

@MainActor
@Test("A press selects the word that the finger landed on, wherever the text moves after that")
func pressSelectsTheWordOfTheFinger() async throws {
    let table = "| a | b |\n| --- | --- |\n| c | rain gauge |"
    let pressed = try await PressedList(table, word: "rain")
    #expect(try pressed.word() == "rain")
    #expect(try pressed.word(movedBy: 40) == "gauge")

    pressed.list.contentOffset.y += 90
    #expect(try pressed.word() == "rain")
    #expect(try pressed.word(movedBy: 40) == "gauge")
    #expect(
        pressed.list.interactionShouldBegin(
            pressed.interaction,
            at: pressed.finger.location(in: pressed.list)
        )
    )

    let earlier = try pressed.place(of: "rain")
    pressed.screen.documents[0]?.append("\n\nOne more")
    pressed.screen.documents[1]?.append("\n| a longer first cell | d |")
    await pressed.screen.settle()
    #expect(try pressed.place(of: "rain").x > earlier.x + 60)
    #expect(try pressed.word() == "rain")
    #expect(try pressed.word(movedBy: 40) == "gauge")
}

@MainActor
@Test("The second tap of a double tap selects the word of the first one, and a new touch its own")
func doubleTapSelectsTheWordOfTheFirstTap() async throws {
    let pressed = try await PressedList("One\n\ntwo\n\nthree\n\nfour\n\nfive", word: "four")
    pressed.list.contentOffset.y -= 30
    pressed.finger.taps = 2
    pressed.land()
    #expect(try pressed.word() == "four")
    pressed.finger.taps = 1
    pressed.land()
    #expect(try pressed.word() != "four")
}

@MainActor
@Test("A press selects the text below the finger once the text that it landed on is another one")
func pressOnChangedTextSelectsTheTextBelow() async throws {
    let changed = try await PressedList("One b&am", word: "m")
    changed.screen.documents[1]?.append("p; c")
    await changed.screen.settle()
    changed.list.contentOffset.y += 60
    #expect(try changed.selectsTheTextBelow)

    let replaced = try await PressedList("One two", word: "two")
    let other = MarkdownScrollView.Item(id: 1, document: MarkdownDocument("Six ten"))
    replaced.list.apply([replaced.screen.item(0), other, replaced.screen.item(2)])
    await replaced.screen.settle()
    replaced.list.contentOffset.y += 60
    #expect(try replaced.selectsTheTextBelow)
}

@MainActor
@Test("A text field keeps the keyboard until the gesture ends that selects text")
func fieldKeepsTheKeyboardDuringAPress() async throws {
    let pressed = try await PressedList("One two", word: "two")
    pressed.beginSelecting()
    #expect(pressed.list.isFirstResponder)
    #expect(pressed.typesInField)
    let point = pressed.finger.location(in: pressed.list)
    let word = try word(atPress: point, in: pressed.list)
    pressed.list.selectedTextRange = word
    #expect(pressed.typesInField)
    pressed.list.interactionDidEnd(pressed.interaction)
    #expect(pressed.typesInField)
    pressed.list.selectedTextRange = word
    #expect(!pressed.typesInField)
    #expect(pressed.list.isFirstResponder)
    #expect(pressed.screen.selectedText == "two")
}

@MainActor
@Test("A press makes the list the first responder at once if no other view or only another list is")
func pressTakesTheFocusAtOnce() async throws {
    let pressed = try await PressedList("One two", word: "two")
    pressed.field.resignFirstResponder()
    pressed.beginSelecting()
    #expect(pressed.list.isFirstResponder)
    #expect(pressed.list.textTouch?.waitsForFirstResponder == false)

    let other = MarkdownScrollView(frame: pressed.list.frame)
    other.isSelectable = true
    pressed.screen.window.addSubview(other)
    other.interactionWillBegin(pressed.interaction)
    #expect(!pressed.list.isFirstResponder)
    #expect(other.textTouch?.waitsForFirstResponder == false)
}

@MainActor
@Test("The list says that it is the first responder only while it is or a press goes on")
func listTellsWhetherItIsTheFirstResponder() async throws {
    let canceled = try await PressedList("One two", word: "two")
    canceled.beginSelecting()
    canceled.list.interactionDidEnd(canceled.interaction)
    await Task.yield()
    #expect(!canceled.list.isFirstResponder)
    #expect(canceled.typesInField)

    canceled.beginSelecting()
    canceled.list.selectAll(nil)
    canceled.list.interactionDidEnd(canceled.interaction)
    await Task.yield()
    #expect(canceled.list.isFirstResponder)
    #expect(!canceled.typesInField)

    let removed = try await PressedList("One two", word: "two")
    removed.beginSelecting()
    removed.list.removeFromSuperview()
    #expect(!removed.list.isFirstResponder)
    removed.screen.window.addSubview(removed.list)
    #expect(!removed.list.isFirstResponder)
    #expect(removed.typesInField)

    let unselectable = try await PressedList("One two", word: "two")
    unselectable.beginSelecting()
    unselectable.list.isSelectable = false
    #expect(!unselectable.list.isFirstResponder)
    #expect(unselectable.typesInField)

    let resigned = try await PressedList("One two", word: "two")
    resigned.beginSelecting()
    resigned.screen.window.endEditing(true)
    #expect(!resigned.list.isFirstResponder)
    #expect(!resigned.typesInField)
}

@MainActor
@Test("A finger that lands leaves the gestures of links, boxes, cards and the scroll as they are")
func touchLeavesOtherGesturesAlone() async throws {
    let text = "[Link](https://example.com)\n\n- [ ] Task\n\n```\ncode\n```"
    let pressed = try await PressedList(text, word: "Link")
    let touch = try #require(pressed.list.textTouch)
    #expect(touch.state == .failed || touch.state == .possible)
    #expect(!touch.cancelsTouchesInView && !touch.delaysTouchesBegan && !touch.delaysTouchesEnded)
    let document = try #require(
        pressed.list.documentViews.values.first { $0.cards.isEmpty == false }
    )
    let others = [pressed.list.panGestureRecognizer] + (document.gestureRecognizers ?? [])
    #expect(others.contains { $0 is UITapGestureRecognizer })
    #expect(others.allSatisfy { !touch.canPrevent($0) && !touch.canBePrevented(by: $0) })
}
