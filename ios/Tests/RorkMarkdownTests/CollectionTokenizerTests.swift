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
