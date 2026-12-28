@testable import RorkMarkdown
import Testing
import UIKit

/// A selection in a document and the Markdown of the selected part.
struct MarkdownSample: CustomTestStringConvertible, Sendable {
    let testDescription: String
    let text: String

    /// The selected part of the text that the document shows, or `nil` for all of it.
    var selection: String?
    let markdown: String

    init(_ name: String, _ text: String, selecting selection: String? = nil, gives: String) {
        testDescription = name
        self.text = text
        self.selection = selection
        markdown = gives
    }
}

private let table = """
    | Gauge | Price | Note |
    | :-- | --: | --- |
    | *Optical* | 85 | a<br>b |
    | Heated | | `x\\|y` |
    """

private let samples = [
    MarkdownSample(
        "all blocks",
        """
        Setext
        ======

        One *two*
        three\\
        four

        * a
          1) b

             c
        * [x] d

        > e
        f

        ~~~swift
        ```
        ~~~

            indented

        $$x$$
        """,
        gives: """
            # Setext

            One *two*
            three\\
            four

            * a
              1) b

                 c
            * [x] d

            > e
            > f

            ````swift
            ```
            ````

            ```
            indented
            ```

            $$
            x
            $$
            """
    ),
    MarkdownSample(
        "a word in bold text",
        "One **bold word** two",
        selecting: "word",
        gives: "**word**"
    ),
    MarkdownSample(
        "bold text that the selection cuts beside a space",
        "One **bold word** two",
        selecting: "bold ",
        gives: "**bold**"
    ),
    MarkdownSample(
        "characters that a backslash escapes",
        "a \\* b \\* c",
        selecting: "* b *",
        gives: "\\* b \\*"
    ),
    MarkdownSample(
        "delimiters beside an escaped character",
        "**\\* a** `` `b` ``",
        gives: "**\\* a** `` `b` ``"
    ),
    MarkdownSample("part of a heading", "## Long title", selecting: "title", gives: "title"),
    MarkdownSample(
        "part of a heading and a paragraph",
        "## Long title\n\nText",
        selecting: "title\nText",
        gives: "## title\n\nText"
    ),
    MarkdownSample(
        "one paragraph of a quote inside a list",
        "- a\n- > one\n  > two\n  >\n  > three",
        selecting: "one\u{2028}two",
        gives: "one\ntwo"
    ),
    MarkdownSample(
        "list items from the middle of the first one",
        "3. one\n4. two\n   - deep\n5. three",
        selecting: "wo\n◦\tdeep\n5.\tth",
        gives: "4. wo\n   - deep\n5. th"
    ),
    MarkdownSample(
        "lines of code",
        "```swift\nlet a = 1\n\nlet b = 2\nlet c = 3\n```",
        selecting: "a = 1\n\u{200B}\nlet b",
        gives: "```swift\na = 1\n\nlet b\n```"
    ),
    MarkdownSample(
        "text that starts like a list after the selection cuts it",
        "Take 1. or - this",
        selecting: "- this",
        gives: "\\- this"
    ),
    MarkdownSample(
        "links with a definition, in angle brackets and with a title",
        "[a *b*][x] <https://example.com/_a_> [c](/d \"e\")\n\n[x]: </f g> \"h\"",
        gives: "[a *b*](</f g> \"h\") <https://example.com/_a_> [c](/d \"e\")"
    ),
    MarkdownSample(
        "part of an address",
        "See https://example.com/_a_b",
        selecting: "com/_a",
        gives: "[com/\\_a](https://example.com/_a_b)"
    ),
    MarkdownSample(
        "part of an image's text and part of a formula",
        "![a cat](none) and $x + y$",
        selecting: "cat and \u{2066}x",
        gives: "![a cat](none) and $x + y$"
    ),
    MarkdownSample(
        "an image in a box",
        "Look: ![a cat](/cat.png) there",
        selecting: ": \u{FFFC}",
        gives: ": ![a cat](/cat.png)"
    ),
    MarkdownSample(
        "a formula in a list item without its marker",
        "- $$x$$",
        selecting: "\u{2066}x\u{2069}",
        gives: "$$\nx\n$$"
    ),
    MarkdownSample(
        "a whole table",
        table,
        gives: """
            | Gauge | Price | Note |
            | :--- | ---: | --- |
            | *Optical* | 85 | a<br>b |
            | Heated |  | `x\\|y` |
            """
    ),
    MarkdownSample(
        "some cells of two rows",
        table,
        selecting: "5\ta\u{2028}b\nHeat",
        gives: """
            | Gauge | Price | Note |
            | :--- | ---: | --- |
            |  | 5 | a<br>b |
            | Heat |  |  |
            """
    ),
    MarkdownSample("one cell", table, selecting: "x|y", gives: "`x|y`"),
    MarkdownSample(
        "cells that end in a line break",
        "| A | B |\n| --- | --- |\n| a<br> | b |",
        selecting: "a\tb",
        gives: "| A | B |\n| --- | --- |\n| a<br> | b |"
    ),
    MarkdownSample(
        "a part of one line of code",
        "```swift\nlet a = `b`\n```",
        selecting: "a = `b`",
        gives: "`` a = `b` ``"
    ),
    MarkdownSample(
        "a formula in a table cell",
        "| A | B |\n| - | - |\n| $x$ | 1 |",
        selecting: "\u{2066}x\u{2069}\t1",
        gives: "| A | B |\n| --- | --- |\n| $x$ | 1 |"
    ),
    MarkdownSample(
        "a part of a name with underscores",
        "The snake_case_name",
        selecting: "_case_",
        gives: "\\_case\\_"
    ),
    MarkdownSample(
        "the number of a list item",
        "12. **one**",
        selecting: "12",
        gives: "12."
    ),
    MarkdownSample(
        "a list item without its marker",
        "- one\n- **two**",
        selecting: "two",
        gives: "**two**"
    ),
    MarkdownSample(
        "code and a table inside a list",
        "- one\n\n  ```swift\n  a\n\n  b\n  ```\n  two\n- | A | B |\n  | - | - |\n  | 1 | 2 |",
        gives: """
            - one

              ```swift
              a

              b
              ```

              two

            - | A | B |
              | --- | --- |
              | 1 | 2 |
            """
    ),
    MarkdownSample(
        "a list from the text below the code in an item",
        "* a\n* ```\n  c\n  ```\n  e\n* f",
        selecting: "e\n•\tf",
        gives: "* e\n* f"
    ),
    MarkdownSample(
        "code that goes on far below its language",
        "```swift\n" + (1...40).map { "\($0)\n" }.joined() + "```\n\nText",
        selecting: "39\n40\nText",
        gives: "```swift\n39\n40\n```\n\nText"
    ),
    MarkdownSample(
        "a part of HTML",
        "<div>*a* b</div>",
        selecting: "*a*",
        gives: "\\*a\\*"
    ),
    MarkdownSample(
        "a part of a tag",
        "Use <a href=\"*x*\"> here",
        selecting: "*x*\"> here",
        gives: "\\*x\\*\"> here"
    ),
    MarkdownSample(
        "a number in brackets that a backslash escapes",
        "See \\[1\\] for more",
        selecting: "[1]",
        gives: "&#91;1\\]"
    ),
    MarkdownSample(
        "a link before code that holds a bracket and a colon",
        "[Python](https://example.com) has `if a[0]:`",
        gives: "[Python](https://example.com) has `if a[0]:`"
    ),
    MarkdownSample(
        "text that looks like the definition of a link",
        "See [one]: two",
        selecting: "[one]: two",
        gives: "\\[one]: two"
    ),
    MarkdownSample(
        "one cell whose lines start like list items",
        "| Steps |\n| --- |\n| - Wash<br> - Dry |",
        selecting: "- Wash\u{2028} - Dry",
        gives: "\\- Wash  \n\\- Dry"
    ),
    MarkdownSample(
        "one cell with two addresses",
        "| Links |\n| --- |\n| https://example.com/a<br>https://example.com/b |",
        selecting: "https://example.com/a\u{2028}https://example.com/b",
        gives: "https://example.com/a  \nhttps://example.com/b"
    ),
    MarkdownSample(
        "an image without a description",
        "See ![](/chart.png) here",
        gives: "See ![](/chart.png) here"
    ),
    MarkdownSample(
        "a part of an address with a character reference",
        "<https://example.com/?q=rain&amp;page=2>",
        selecting: "rain",
        gives: "[rain](https://example.com/?q=rain&page=2)"
    ),
    MarkdownSample(
        "one cell with a line break",
        "| A |\n| --- |\n| first<br><br>second |",
        selecting: "first\u{2028}\u{2028}second",
        gives: "first  \n\\\nsecond"
    ),
    MarkdownSample(
        "rows from an empty cell on",
        "| A | B |\n| - | - |\n| one | |\n| two | |",
        selecting: "\t\ntwo",
        gives: "| A | B |\n| --- | --- |\n|  |  |\n| two |  |"
    ),
    MarkdownSample(
        "a heading in a quote that ends in a formula",
        "> # A $x$\n>\n> Next",
        selecting: "A \u{2066}x\u{2069}",
        gives: "# A $x$"
    ),
    MarkdownSample(
        "text after an invisible character at the start of the document",
        "\u{200B}\u{200B}**One**",
        selecting: "\u{200B}One",
        gives: "\u{200B}\u{200B}**One**"
    ),
]

@MainActor
@Test("The Markdown of a selection gives its text with its formatting", arguments: samples)
func markdownKeepsTheFormatting(sample: MarkdownSample) async throws {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        mathDelimiters: .all
    )
    document.layout.setImageRenderer(ImageRenderer(BoxRenderer()))
    document.update(text: sample.text, isComplete: true)
    let layout = document.layout
    await layout.waitForLayout()
    let start = try #require(layout.textStart)
    let end = try #require(layout.textEnd)
    let text = layout.text(from: start, to: end) as NSString
    let range = sample.selection.map { text.range(of: $0) } ?? NSRange(0..<text.length)
    try #require(range.location != NSNotFound, "The document shows \(text).")
    let lower = try #require(layout.position(start, movedBy: range.location))
    let upper = try #require(layout.position(lower, movedBy: range.length))
    #expect(layout.excerpt(from: lower, to: upper)?.markdown() == sample.markdown)
}

@MainActor
@Test(
    "The Markdown of a streaming document stays complete while its last part still arrives",
    arguments: [
        ("**See [the guide](https://example.com/gui", "**See [the guide](<>)**"),
        ("One **bold ", "One **bold**"),
        ("- [x] Bread\n  - [ ] ", "- [x] Bread\n  - [ ]"),
        ("The area\n\n$$\n", "The area"),
        ("The sum $a + b", "The sum"),
        ("Read **[the guide", "Read"),
        ("See ![a cat](https://example.com/ca", "See"),
    ]
)
func markdownClosesUnfinishedText(text: String, markdown: String) async throws {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        pause: { _ in await suspendForever() }
    )
    document.layout.setImageRenderer(ImageRenderer(BoxRenderer()))
    document.update(text: text, isComplete: false)
    await document.layout.waitForLayout()
    let start = try #require(document.layout.textStart)
    let end = try #require(document.layout.textEnd)
    let excerpt = try #require(document.layout.excerpt(from: start, to: end))
    #expect(excerpt.markdown() == markdown)
}

@MainActor
@Test("The Markdown of the text after an open dollar sign holds only what the selection holds")
func markdownCutsTheTextOfAWaitingFormula() async throws {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        pause: { _ in }
    )
    let layout = document.layout
    document.update(text: "It costs $a + b", isComplete: false)
    func end() async -> DocumentTextPosition? {
        await layout.waitForLayout()
        return layout.textEnd
    }
    let hidden = await end()
    for _ in 0..<1_000 where await end() == hidden {
        await Task.yield()
    }
    let start = try #require(layout.textStart)
    let upper = try #require(await end())
    let lower = try #require(layout.position(upper, movedBy: -1))
    #expect(layout.excerpt(from: lower, to: upper)?.markdown() == "b")
    #expect(layout.excerpt(from: start, to: upper)?.markdown() == "It costs $a + b")
}

@MainActor
@Test("The Markdown of an excerpt stays the same while the document goes on")
func markdownKeepsTheTextOfItsMoment() async throws {
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: "One **tw", isComplete: false)
    await document.layout.waitForLayout()
    let start = try #require(document.layout.textStart)
    let end = try #require(document.layout.textEnd)
    let excerpt = try #require(document.layout.excerpt(from: start, to: end))
    document.update(text: "One **two** three", isComplete: true)
    await document.layout.waitForLayout()
    #expect(excerpt.markdown() == "One **tw**")
}

@MainActor
@Test("The Markdown of a selection keeps its formatting while a new look waits for its layout")
func markdownFitsTheTextOnTheScreen() async throws {
    let jobs = HeldJobs()
    jobs.isHolding = false
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule
    )
    let layout = document.layout
    layout.setImageRenderer(ImageRenderer(BoxRenderer()))
    document.update(text: "A **bold** ![cat](/cat.png) here", isComplete: true)
    await layout.waitForLayout()
    let start = try #require(layout.textStart)
    let end = try #require(layout.textEnd)
    let upper = try #require(layout.position(end, movedBy: -1))
    let markdown = "A **bold** ![cat](/cat.png) her"
    jobs.isHolding = true

    layout.setStyle(TextSize.largest.style)
    #expect(layout.excerpt(from: start, to: upper)?.markdown() == markdown)
    #expect(layout.excerpt(from: start, to: upper)?.html() != nil)

    layout.setImageRenderer(nil)
    #expect(layout.excerpt(from: start, to: upper)?.markdown() == markdown)
    #expect(layout.excerpt(from: start, to: upper)?.html() != nil)
}
