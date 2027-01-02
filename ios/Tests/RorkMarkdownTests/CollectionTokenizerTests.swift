import Testing
import UIKit

@testable import RorkMarkdown
@testable import RorkMarkdownScrollView

/// The items in the middle are a view of the app and an empty document.
///
/// The parentheses and the full stop take no press of their own, as in a `UITextView`.
/// For a key that extends a selection by a word, UIKit asks for the edge of a word once inside a word and
/// twice between two words (iOS 26.5 and 27.2 simulators, 2027-01-02).
@MainActor
@Test("A key that extends a selection by a word goes on in the next item with text")
func keysForWordsGoOverItems() async throws {
    let screen = try ListScreen(items: ["The end.", "@A view", "", "(Next) one"])
    await screen.settle()
    let list = screen.list

    func selectedText(isForward: Bool, presses: Int) throws -> String {
        let direction = UITextDirection.storage(isForward ? .forward : .backward)
        let words = list.tokenizer
        let start = isForward ? list.beginningOfDocument : list.endOfDocument
        var end = start
        for _ in 0..<presses {
            let isInWord = words.isPosition(end, withinTextUnit: .word, inDirection: direction)
            for _ in 0..<(isInWord ? 1 : 2) {
                end = try #require(
                    words.position(from: end, toBoundary: .word, inDirection: direction)
                )
            }
        }
        return list.text(in: try #require(list.textRange(from: start, to: end))) ?? ""
    }

    #expect(try selectedText(isForward: true, presses: 2) == "The end")
    #expect(try selectedText(isForward: true, presses: 3).hasSuffix("Next"))
    #expect(try selectedText(isForward: false, presses: 2) == "Next) one")
    #expect(try selectedText(isForward: false, presses: 3).hasPrefix("end."))
}

/// The questions that UIKit asks before it scrolls to the end that a key moved (iOS 26.5 and 27.2
/// simulators, 2027-01-02).
@MainActor
struct ScrollWithKeysTests {
    private func screen() async throws -> ListScreen {
        let screen = try ListScreen(items: (0..<40).map { ListScreen.text($0) })
        await screen.settle()
        return screen
    }

    private func position(of item: Int, isEnd: Bool = false, in list: MarkdownScrollView)
        -> CollectionTextPosition
    {
        .init(.init(item: list.order[item], position: isEnd ? .end : .start))
    }

    @Test("Words and lines are found in an item that the screen has not shown yet")
    func findsTextOffScreen() async throws {
        let list = try await screen().list
        let forward = UITextDirection.storage(.forward)
        let start = position(of: 30, in: list)
        try #require(list.documentViews[start.position.item] == nil)

        let word = try #require(
            list.tokenizer.position(from: start, toBoundary: .word, inDirection: forward)
        )
        #expect(list.textRange(from: start, to: word).flatMap(list.text) == "Item")

        let end = position(of: 31, isEnd: true, in: list)
        let line = try #require(
            list.tokenizer.position(
                from: end,
                toBoundary: .line,
                inDirection: .storage(.backward)
            )
        )
        let text = list.textRange(from: line, to: end).flatMap(list.text) ?? ""
        #expect(text.hasSuffix("on a phone.") && !text.contains("Item"))
    }

    @Test(
        "A move by words stops at a text that waits for its layout or for the parser",
        arguments: [200, 4_000]
    )
    func stopsAtTextWithoutLayout(sentences: Int) throws {
        let long = String(repeating: "A long paragraph. ", count: sentences)
        let items = (0..<40).map { $0 == 30 ? long : ListScreen.text($0) }
        let list = try ListScreen(items: items).list
        let forward = UITextDirection.storage(.forward)

        var end = position(of: 29, isEnd: true, in: list)
        for _ in 0..<2 {
            let next = list.tokenizer.position(from: end, toBoundary: .word, inDirection: forward)
            end = try #require(next as? CollectionTextPosition)
        }
        #expect(end.position == position(of: 30, in: list).position)

        let start = list.beginningOfDocument
        let firstEnd = position(of: 0, isEnd: true, in: list)
        list.selectedTextRange = list.textRange(from: start, to: firstEnd)
        list.selectedTextRange = list.textRange(from: start, to: end)
        #expect(list.bounds.contains(list.caretRect(for: end).origin))
    }

    @Test("The first line of a range that starts far above the screen is not on the screen")
    func findsFirstLineOffScreen() async throws {
        let screen = try await screen()
        let list = screen.list
        let start = position(of: 1, in: list)
        screen.scroll(to: list.caretRect(for: start).minY + 2_000)

        let range = try #require(list.textRange(from: start, to: list.endOfDocument))
        #expect(list.firstRect(for: range).minY == list.caretRect(for: start).minY)
        #expect(!list.firstRect(for: range).isEmpty)
    }

    @Test("A selection up to a word in an item off the screen waits for the scroll of UIKit")
    func staysForWordOffScreen() async throws {
        let list = try await screen().list
        let start = list.beginningOfDocument
        let word = try #require(
            list.tokenizer.position(
                from: position(of: 30, in: list),
                toBoundary: .word,
                inDirection: .storage(.forward)
            )
        )
        let offset = list.contentOffset
        let firstEnd = position(of: 0, isEnd: true, in: list)
        list.selectedTextRange = list.textRange(from: start, to: firstEnd)
        list.selectedTextRange = list.textRange(from: start, to: word)
        #expect(list.contentOffset == offset)
    }

    @Test(
        "A selection up to the last or the first item scrolls there and stays while a reply grows",
        arguments: [true, false]
    )
    func scrollsToUnseenItem(isForward: Bool) async throws {
        let screen = try await screen()
        let list = screen.list
        if !isForward {
            list.scrollToEnd(animated: false)
        }
        let start = isForward ? list.beginningOfDocument : list.endOfDocument
        let end = isForward ? list.endOfDocument : list.beginningOfDocument
        let word = try #require(
            list.tokenizer.position(
                from: start,
                toBoundary: .word,
                inDirection: .storage(isForward ? .forward : .backward)
            )
        )
        list.selectedTextRange = list.textRange(from: start, to: word)
        list.selectedTextRange = list.textRange(from: start, to: end)

        let caret = list.caretRect(for: end)
        #expect(caret.height > 0 && caret.height < 40)
        #expect(caret.minY >= list.bounds.minY && caret.maxY <= list.bounds.maxY)

        let offset = list.contentOffset.y
        screen.documents[39]?.update(text: ListScreen.text(39, paragraphs: 20), isComplete: false)
        await screen.settle()
        #expect(list.contentOffset.y == offset)
    }
}
