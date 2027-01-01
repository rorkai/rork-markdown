import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown
@testable import RorkMarkdownScrollView

/// Cards in an item of a list, so that a finger can also press beside them.
private let cardTexts = [
    code("rain = step(4) ", count: 12),
    code("今日は雨が降ります", count: 8),
    table("Text", cells: Array(repeating: "Rain gauge", count: 12)),
    table("אב", cells: Array(repeating: "מחירים", count: 12)),
    table("Text", cells: Array(repeating: "Long heading<br>A", count: 8)),
    table("Text", cells: ["rain gauge"] + Array(repeating: "$a + b$", count: 11)),
    table("Text", cells: Array(repeating: "$a + b$", count: 11) + ["rain gauge"]),
]

private func code(_ line: String, count: Int) -> String {
    "- Text\n\n  ```\n  \(String(repeating: line, count: count))\n  ```"
}

private func table(_ text: String, cells: [String]) -> String {
    let row = cells.map { "| \($0) " }.joined() + "|"
    let line = String(repeating: "| --- ", count: cells.count) + "|"
    return "- \(text)\n\n  \(row)\n  \(line)\n  \(row)"
}

/// Returns the word that UIKit selects for a long press at a point (iOS 26.5 and 27.2 simulators,
/// 2026-12-30).
@MainActor
func word(atPress point: CGPoint, in view: any UITextInput) throws -> UITextRange {
    let position = try #require(view.closestPosition(to: point))
    let words = view.tokenizer
    for direction in [UITextStorageDirection.forward, .backward] {
        let word = words.rangeEnclosingPosition(
            position,
            with: .word,
            inDirection: .storage(direction)
        )
        if let word {
            return word
        }
    }
    let end = try #require(
        words.position(from: position, toBoundary: .word, inDirection: .storage(.backward))
    )
    let word = words.rangeEnclosingPosition(
        end,
        with: .word,
        inDirection: .storage(.backward)
    )
    return try #require(view.textRange(from: word?.start ?? end, to: position))
}

/// Expects that long presses at both edges of a card select text that shows, however far the card is
/// scrolled.
///
/// While the finger rests, iOS 26.5 extends the selection to the position closest to it. That must not
/// take in the tab that stands for the edge of a table's cell.
@MainActor
private func expectPressesSelectShownText(
    on card: CardView,
    in view: some UIView & UITextInput
) throws {
    let scrollView = card.scrollView
    let hidden = scrollView.contentSize.width - scrollView.bounds.width
    try #require(hidden > 200)
    let frame = card.convert(card.bounds, to: view)
    for offset in stride(from: 0, through: hidden, by: 4) {
        scrollView.contentOffset.x = offset
        view.layoutIfNeeded()
        for x in [-9, 1, 3, 9].flatMap({ [frame.minX + $0, frame.maxX - $0] }) {
            let point = CGPoint(x: x, y: frame.maxY - 20)
            let word = try word(atPress: point, in: view)
            let widths = view.selectionRects(for: word).map(\.rect.width)
            let text = view.text(in: word) ?? ""
            #expect(widths.contains { $0 > 0 }, "\(text) at \(x) after \(offset) points")
            let position = try #require(view.closestPosition(to: point))
            for end in [word.start, word.end] {
                let extended = try #require(view.textRange(from: position, to: end))
                let text = view.text(in: extended) ?? ""
                #expect(!text.contains("\t"), "\(text) at \(x) after \(offset) points")
            }
        }
    }
}

@MainActor
@Test("A long press at the edge of a scrolled card selects a word that shows", arguments: cardTexts)
func pressAtTheEdgeOfACardSelectsShownWord(text: String) async throws {
    let hosted = try await HostedSurface(text: text, mathDelimiters: .all)
    let card = try #require(hosted.surface.cards.first)
    try expectPressesSelectShownText(on: card, in: hosted.surface)
}

@MainActor
@Test(
    "A long press at the edge of a scrolled card in a list selects a word that shows",
    arguments: [cardTexts[0], cardTexts[5]]
)
func pressAtTheEdgeOfACardInAListSelectsShownWord(text: String) async throws {
    let screen = try ListScreen(items: [text])
    await screen.settle()
    let view = try #require(screen.list.documentViews.values.first)
    let card = try #require(view.cards.first)
    try expectPressesSelectShownText(on: card, in: screen.list)
}
