import Foundation
import RorkMarkdown
import Testing

@MainActor
private func shownText(of document: ReplyDocument) async -> [String] {
    await document.layout.laidOut()
    return document.layout.allUnits().map {
        $0.layout.text.trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

@MainActor
@Test("A reply shows its latest text after it grows, changes, or grows again once complete")
func replyShowsLatestText() async {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: "# Plan\n\nFirst st", isComplete: false)
    document.update(text: "# Plan\n\nFirst step\n\n- One", isComplete: false)
    let streamed = await shownText(of: document)
    #expect(streamed == ["Plan", "First step", "•\tOne"])

    document.update(text: "Another reply", isComplete: false)
    let replaced = await shownText(of: document)
    #expect(replaced == ["Another reply"])

    document.update(text: "Another reply", isComplete: true)
    document.update(text: "Another reply\n\nWith more", isComplete: true)
    let extended = await shownText(of: document)
    #expect(extended == ["Another reply", "With more"])
}

@MainActor
@Test("A complete reply given the same text again keeps its layouts")
func sameCompleteTextKeepsLayouts() async {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: "# Plan\n\nFirst step", isComplete: true)
    await document.layout.laidOut()
    let serials = document.layout.allUnits().map(\.serial)
    document.update(text: "# Plan\n\nFirst step", isComplete: true)
    await document.layout.laidOut()
    #expect(document.layout.allUnits().map(\.serial) == serials)
}
