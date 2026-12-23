import RorkMarkdown
import Testing
import UIKit

@MainActor
private func elements(of surface: MarkdownSurfaceView) -> [UIAccessibilityElement] {
    (surface.accessibilityElements ?? []).compactMap { $0 as? UIAccessibilityElement }
}

@MainActor
@Test("The elements of text and code stay and read the latest text while the reply streams in")
func elementsStayWhileTextStreamsIn() async throws {
    let start = """
        > ## Help
        >
        > See [the guide](https://example.com/1).

        ```swift
        let a = 1
        ```

        Then solve
        """
    let hosted = try await HostedSurface(
        text: start,
        drawsTextWithMetal: false,
        isComplete: false,
        laysOutTextWithCore: true,
        mathDelimiters: .all
    )
    var opened: [String] = []
    hosted.surface.onOpenLink = { opened.append($0) }
    let before = elements(of: hosted.surface)
    #expect(
        before.map(\.accessibilityLabel) == [
            "Help", "See the guide.", "the guide", "swift", "Copy code", "let a = 1", "Then solve",
        ]
    )
    #expect(before[0].accessibilityTraits == .header)

    let more = " for $x$ [by hand](https://example.com/2)"
    hosted.document.update(text: start + more, isComplete: false)
    await hosted.document.layout.laidOut()
    hosted.surface.layoutIfNeeded()
    let after = elements(of: hosted.surface)
    #expect(
        after.map(\.accessibilityLabel) == [
            "Help", "See the guide.", "the guide", "swift", "Copy code", "let a = 1",
            "Then solve for", "x", "by hand", "by hand",
        ]
    )
    #expect(zip(before, after).allSatisfy { $0 === $1 })
    #expect(after[2].accessibilityActivate())
    #expect(opened == ["https://example.com/1"])

    hosted.surface.reply = nil
    #expect(after[0].accessibilityLabel == nil)
    #expect(!after[2].accessibilityActivate())
}

@MainActor
@Test(
    "VoiceOver reads each item of a nested list on its own and says which tasks are done",
    arguments: TextEngine.allCases
)
func voiceOverReadsTasksOneByOne(engine: TextEngine) async {
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: engine.laysOutTextWithCore
    )
    let list = """
        - [x] Pack
          - [ ] Tent
          - Stove

          Leave early
        - [ ] Unpack

        > 1. One
        >
        > Below
        """
    document.update(text: list, isComplete: true)
    await document.layout.laidOut()
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
    )
    surface.reply = document.layout
    let elements = elements(of: surface)
    #expect(
        elements.map(\.accessibilityLabel) == [
            "Pack", "Tent", "◦\tStove", "Leave early", "Unpack",
            "1.\tOne", "Below",
        ]
    )
    #expect(
        elements.map(\.accessibilityValue) == [
            "checked", "not checked", nil, nil, "not checked", nil, nil,
        ]
    )
    let tops = elements.map(\.accessibilityFrameInContainerSpace.minY)
    #expect(zip(tops, tops.dropFirst()).allSatisfy { $0 < $1 })
}

@MainActor
@Test("The tasks of a Russian reply say in Russian whether they are done, also those of one word")
func tasksReadInTheLanguageOfTheReply() async {
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: true
    )
    document.update(
        text: """
            - [x] Вода
            - [ ] Газовая горелка
            - [ ] Спальный мешок и палатка
            """,
        isComplete: true
    )
    await document.layout.laidOut()
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
    )
    surface.reply = document.layout
    #expect(
        elements(of: surface).map(\.accessibilityValue) == [
            "отмечено", "не отмечено", "не отмечено",
        ]
    )
}
