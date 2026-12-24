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
            "Help", "See the guide.", "the guide", "Swift", copyLabel, "let a = 1", "Then solve",
        ]
    )
    #expect(before[0].accessibilityTraits == .header)

    let more = " for $x$ [by hand](https://example.com/2)"
    hosted.document.update(text: start + more, isComplete: false)
    await hosted.document.layout.laidOut()
    #expect(before[6].accessibilityLabel == "Then solve for")
    hosted.surface.layoutIfNeeded()
    let after = elements(of: hosted.surface)
    #expect(
        after.map(\.accessibilityLabel) == [
            "Help", "See the guide.", "the guide", "Swift", copyLabel, "let a = 1",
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
@Test("The elements of a list stay while code in it streams in and splits the list")
func elementsStayWhileCodeInAListStreamsIn() async throws {
    let steps = [
        "1. Open the file", "\n\n   ```swift\n   let a = 1", "\n   let b = 2\n   ```",
        "\n\n   Save it\n2. ```sh\n   make", "\n   ```\n3. Done",
    ]
    let hosted = try await HostedSurface(
        text: steps[0],
        drawsTextWithMetal: false,
        isComplete: false,
        laysOutTextWithCore: true
    )
    var known: [UIAccessibilityElement] = []
    for (index, expected) in [
        ["1.\tOpen the file"],
        ["1.\tOpen the file", "Swift", copyLabel, "let a = 1"],
        ["1.\tOpen the file", "Swift", copyLabel, "let a = 1\nlet b = 2"],
        [
            "1.\tOpen the file", "Swift", copyLabel, "let a = 1\nlet b = 2", "Save it", "2.",
            "Shell", copyLabel, "make",
        ],
        [
            "1.\tOpen the file", "Swift", copyLabel, "let a = 1\nlet b = 2", "Save it", "2.",
            "Shell", copyLabel, "make", "3.\tDone",
        ],
    ].enumerated() {
        hosted.document.update(text: steps[...index].joined(), isComplete: false)
        await hosted.document.layout.laidOut()
        hosted.surface.layoutIfNeeded()
        let elements = elements(of: hosted.surface)
        #expect(elements.map(\.accessibilityLabel) == expected)
        #expect(zip(known, elements).allSatisfy { $0 === $1 })
        known = elements
    }
}

@MainActor
@Test("The elements of a list stay while tables in it stream in and split the list")
func elementsStayWhileTablesInAListStreamIn() async throws {
    let steps = [
        "1. Open the lid", "\n\n   | Day | Rain |\n   | --- | --- |\n   | One | 4",
        ".2 |\n   | Two | 5 |", "\n\n   Save it\n2. Day | Rain\n",
        "   --- | ---\n   Six | 7", "\n3. Done",
    ]
    let hosted = try await HostedSurface(
        text: steps[0],
        drawsTextWithMetal: false,
        isComplete: false,
        laysOutTextWithCore: true
    )
    var known: [UIAccessibilityElement] = []
    var cell: NSObject?
    for (index, expected) in [
        ["1.\tOpen the lid"],
        ["1.\tOpen the lid", "2 rows"],
        ["1.\tOpen the lid", "3 rows"],
        ["1.\tOpen the lid", "3 rows", "Save it", "2.\tDay | Rain"],
        ["1.\tOpen the lid", "3 rows", "Save it", "2.", "2 rows"],
        ["1.\tOpen the lid", "3 rows", "Save it", "2.", "2 rows", "3.\tDone"],
    ].enumerated() {
        hosted.document.update(text: steps[...index].joined(), isComplete: false)
        await hosted.document.layout.laidOut()
        hosted.surface.layoutIfNeeded()
        let elements = elements(of: hosted.surface)
        let shown = elements.map { element in
            (element as? TableElement).map { "\($0.accessibilityRowCount()) rows" }
                ?? element.accessibilityLabel
        }
        #expect(shown == expected)
        #expect(zip(known, elements).allSatisfy { $0 === $1 })
        known = elements
        let table = elements.lazy.compactMap { $0 as? TableElement }.first
        let latest = table?.accessibilityDataTableCellElement(forRow: 1, column: 1) as? NSObject
        #expect(cell == nil || latest === cell)
        cell = latest
    }
    #expect((cell as? TableCellElement)?.accessibilityLabel == "4.2")
}

@MainActor
@Test("A link keeps its element when a definition turns text before it into a link")
func linkStaysWhenAnEarlierLinkArrives() async throws {
    let start = "See [this][ref] or [the guide](https://example.com/1)."
    let hosted = try await HostedSurface(
        text: start,
        drawsTextWithMetal: false,
        isComplete: false,
        laysOutTextWithCore: true
    )
    var opened: [String] = []
    hosted.surface.onOpenLink = { opened.append($0) }
    let guide = try #require(elements(of: hosted.surface).last)

    hosted.document.update(text: start + "\n\n[ref]: https://example.com/2", isComplete: true)
    await hosted.document.layout.laidOut()
    #expect(guide.accessibilityLabel == "the guide")
    #expect(guide.accessibilityActivate())
    #expect(opened == ["https://example.com/1"])
    let after = elements(of: hosted.surface)
    #expect(after.map(\.accessibilityLabel) == ["See this or the guide.", "this", "the guide"])
    #expect(after.last === guide)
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
        - [x]
          - Leave

        > 1. One
        >
        > ## Below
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
            "◦\tLeave", "1.\tOne", "Below",
        ]
    )
    #expect(
        elements.map(\.accessibilityValue) == [
            "checked", "not checked, Level 2", "Level 2", nil, "not checked",
            "checked, Level 2", "Blockquote", nil,
        ]
    )
    #expect(elements.last?.accessibilityTraits == .header)
    let tops = elements.map(\.accessibilityFrameInContainerSpace.minY)
    #expect(zip(tops, tops.dropFirst()).allSatisfy { $0 < $1 })
}

@MainActor
@Test(
    "VoiceOver tells the level of a heading and where a quote starts, also inside an item",
    arguments: TextEngine.allCases
)
func voiceOverReadsHeadingLevelsAndQuotes(engine: TextEngine) async {
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: engine.laysOutTextWithCore
    )
    let plan = """
        ## Plan

        > ### Pack
        >
        > First the tent.
        >
        > Then the stove.
        >
        > > Bring gas.
        >
        > Then leave.

        - Call home

          > We are fine.

          Then sleep.
        """
    document.update(text: plan, isComplete: true)
    await document.layout.laidOut()
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
    )
    surface.reply = document.layout
    let elements = elements(of: surface)
    #expect(
        elements.map(\.accessibilityLabel) == [
            "Plan", "Pack", "First the tent.\nThen the stove.", "Bring gas.", "Then leave.",
            "•\tCall home", "We are fine.", "Then sleep.",
        ]
    )
    #expect(
        elements.map(\.accessibilityValue) == [
            nil, "Blockquote", nil, "Blockquote", nil, nil, "Blockquote", nil,
        ]
    )
    let headings = elements.prefix { $0.accessibilityTraits == .header }
        .compactMap(\.accessibilityAttributedLabel)
    #expect(headings.map(\.string) == ["Plan", "Pack"])
    let levels = headings.map {
        $0.attribute(.accessibilityTextHeadingLevel, at: 0, effectiveRange: nil) as? Int
    }
    #expect(levels == [2, 3])
}

@MainActor
@Test("Tasks say whether they are done in the language of their reply, also tasks of one word")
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

    let next = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: true
    )
    next.update(text: "- [x] Water\n- [ ] Gas stove\n- [ ] Sleeping bag and tent", isComplete: true)
    await next.layout.laidOut()
    surface.reply = next.layout
    #expect(
        elements(of: surface).map(\.accessibilityValue) == [
            "checked", "not checked", "not checked",
        ]
    )
}
