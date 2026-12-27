@testable import RorkMarkdown
import Testing
import UIKit

/// A selection in a document and the HTML that copying it gives after its
/// ``DocumentExcerpt/opening``.
struct HTMLSample: CustomTestStringConvertible, Sendable {
    let testDescription: String
    let text: String

    /// The selected part of the text that the document shows, or `nil` for all of it.
    var selection: String?

    /// The HTML, or `nil` when the selection has no formatting.
    let html: String?

    init(_ name: String, _ text: String, selecting selection: String? = nil, gives: String?) {
        testDescription = name
        self.text = text
        self.selection = selection
        html = gives
    }
}

private let table = """
    | Gauge | Price | Note |
    | :-- | --: | --- |
    | *Optical* | 85 | a<br>b |
    | Heated | | `x\\|y` |
    """

private let code = "<code style=\"white-space: pre-wrap\">"

private let samples = [
    HTMLSample(
        "characters with a meaning in HTML",
        "**a < b & \"c\"** &lt;i>\n\n```\n<b>\"\u{301}\n```",
        gives: "<p><strong>a &lt; b &amp; &quot;c&quot;</strong> &lt;i&gt;</p>"
            + "<pre><code>&lt;b&gt;&quot;\u{301}</code></pre>"
    ),
    HTMLSample(
        "links that another app can open and links that it cannot",
        """
        [a](https://example.com/?b=1&c="d"\u{301}) [b](mailto:a@example.com) [c](TEL:1) \
        [d](/guide) [e](javascript:f) [g](https)
        """,
        gives: "<a href=\"https://example.com/?b=1&amp;c=&quot;d&quot;\u{301}\">a</a> "
            + "<a href=\"mailto:a@example.com\">b</a> <a href=\"TEL:1\">c</a> d e g"
    ),
    HTMLSample(
        "images with and without a box",
        "*x* ![a **cat**](/cat.png) ![\"dog\"](none)",
        gives: "<em>x</em> a cat &quot;dog&quot;"
    ),
    HTMLSample(
        "part of a formula",
        "*Sum:* $x < y$",
        selecting: ": \u{2066}x",
        gives: "<em>:</em> $x &lt; y$"
    ),
    HTMLSample(
        "cells from the middle of one row to the middle of the next",
        table,
        selecting: "cal\t85\ta\u{2028}b\nHea",
        gives: "<table><tr><td><em>cal</em></td><td>85</td><td>a<br>b</td></tr>"
            + "<tr><td>Hea</td><td></td><td></td></tr></table>"
    ),
    HTMLSample(
        "a table from its header",
        table,
        selecting: "Price\tNote\nOpt",
        gives: "<table><tr><th></th><th>Price</th><th>Note</th></tr>"
            + "<tr><td><em>Opt</em></td><td></td><td></td></tr></table>"
    ),
    HTMLSample("part of one cell", table, selecting: "x|", gives: "\(code)x|</code>"),
    HTMLSample(
        "a row whose first cell is empty",
        "| A | B |\n| - | - |\n| | **c** |",
        selecting: "\tc",
        gives: "<table><tr><td></td><td><strong>c</strong></td></tr></table>"
    ),
    HTMLSample(
        "a table with one column and an empty cell",
        "| A |\n| - |\n| |\n| **b** |",
        gives: "<table><tr><th>A</th></tr><tr><td></td></tr>"
            + "<tr><td><strong>b</strong></td></tr></table>"
    ),
    HTMLSample(
        "one line of code",
        "```\nif a {\n  b  = 1\n}\n```",
        selecting: "  b  =",
        gives: "\(code)  b  =</code>"
    ),
    HTMLSample(
        "a link and bold text that end inside a character",
        "# [\u{1F469}](https://example.com)\u{200D}\u{1F4BB} **e**\u{301}",
        gives: "<a href=\"https://example.com\">\u{1F469}\u{200D}\u{1F4BB}</a> "
            + "<strong>e\u{301}</strong>"
    ),
    HTMLSample(
        "a formula in a table cell",
        "| A | B |\n| - | - |\n| $x$ | 1 |",
        selecting: "x\u{2069}\t1",
        gives: "<table><tr><td>$x$</td><td>1</td></tr></table>"
    ),
    HTMLSample(
        "a display formula that starts a list item",
        "- $$x^2$$\n- b",
        gives: "<ul><li><p>$$x^2$$</p></li><li>b</li></ul>"
    ),
    HTMLSample(
        "a numbered list inside a list item",
        "- a\n  1. b\n  2. c",
        selecting: "1.\tb\n2.\tc",
        gives: "<ol><li>b</li><li>c</li></ol>"
    ),
    HTMLSample(
        "list items that start with code or are empty",
        "3. ```\n   a\n   ```\n4.\n5. b",
        gives: "<ol start=\"3\"><li><pre><code>a</code></pre></li><li></li><li>b</li></ol>"
    ),
    HTMLSample(
        "tasks from the text of the first one",
        "- [x] **a**\n- [ ] b\n  1. [ ] c\n- d",
        selecting: "a\n\tb\n\tc\n•\td",
        gives: "<ul><li>\u{2611} <strong>a</strong></li>"
            + "<li>\u{2610} b<ol><li>\u{2610} c</li></ol></li><li>d</li></ul>"
    ),
    HTMLSample("text without formatting", "# One\n\nTwo", selecting: "wo", gives: nil),
    HTMLSample("the number of a list item", "12. **one**", selecting: "12", gives: nil),
    HTMLSample(
        "code and a table inside a list",
        "- one\n\n  ```swift\n  a\n\n  b\n  ```\n  two\n- | A | B |\n  | - | - |\n  | 1 | 2 |",
        gives: "<ul><li>one<pre><code>a\n\nb</code></pre><p>two</p></li>"
            + "<li><table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table></li>"
            + "</ul>"
    ),
    HTMLSample(
        "list items that start with code and go on below it",
        "3. ```\n   a\n   ```\n   b\n4. - ```\n     c\n     ```\n   - d\n\n   e",
        gives: "<ol start=\"3\"><li><pre><code>a</code></pre><p>b</p></li>"
            + "<li><ul><li><pre><code>c</code></pre></li><li>d</li></ul><p>e</p></li></ol>"
    ),
    HTMLSample(
        "a list from the code in its second item",
        "1. a\n2. b\n   ```\n   c\n   d\n   ```\n   e\n3. f",
        selecting: "d\ne\n3.\tf",
        gives: "<ol start=\"2\"><li><pre><code>d</code></pre><p>e</p></li><li>f</li></ol>"
    ),
    HTMLSample(
        "a list from the text below the code in an item",
        "1. a\n2. ```\n   c\n   ```\n   e\n3. f",
        selecting: "e\n3.\tf",
        gives: "<ol start=\"2\"><li>e</li><li>f</li></ol>"
    ),
    HTMLSample(
        "tasks that code splits",
        "- [x] a\n  ```\n  b\n  ```\n  c\n- [ ] d",
        gives: "<ul><li>\u{2611} a<pre><code>b</code></pre><p>c</p></li>"
            + "<li>\u{2610} d</li></ul>"
    ),
    HTMLSample(
        "tasks from the text below the code in the first one",
        "- [x] a\n  ```\n  b\n  ```\n  c\n- [ ] d",
        selecting: "c\n\td",
        gives: "<ul><li>\u{2611} c</li><li>\u{2610} d</li></ul>"
    ),
    HTMLSample(
        "code inside a list",
        "- a\n  ```\n  b\n  c\n  ```",
        selecting: "b\nc",
        gives: "<pre><code>b\nc</code></pre>"
    ),
    HTMLSample(
        "a quote that long code splits",
        "> a\n>\n> ```\n" + (1...40).map { "> \($0)\n" }.joined() + "> ```\n>\n> > b",
        gives: "<blockquote><p>a</p><pre><code>"
            + (1...40).map { "\($0)" }.joined(separator: "\n")
            + "</code></pre><blockquote><p>b</p></blockquote></blockquote>"
    ),
    HTMLSample(
        "list items from the middle of the first one",
        "3. one\n4. two\n   - deep\n5. three",
        selecting: "wo\n◦\tdeep\n5.\tth",
        gives: "<ol start=\"4\"><li>wo<ul><li>deep</li></ul></li><li>th</li></ol>"
    ),
    HTMLSample(
        "a heading, a quote and a part of code",
        "## One\n\n> two\n> ~~three~~\n\n```\nlet a = 1\n```",
        selecting: "ne\ntwo\u{2028}three\nlet a",
        gives: "<h2>ne</h2><blockquote><p>two<br><s>three</s></p></blockquote>"
            + "<pre><code>let a</code></pre>"
    ),
]

@MainActor
@Test("Copied HTML holds the selected text with tags for its structure", arguments: samples)
func copiedHTMLHoldsTheSelectedText(sample: HTMLSample) async throws {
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
    let html = sample.html.map { DocumentExcerpt.opening + $0 }
    #expect(layout.excerpt(from: lower, to: upper)?.html() == html)
}

@MainActor
@Test("Copied HTML gives the text on the screen while new text waits for its layout")
func copiedHTMLFitsTheShownText() async throws {
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: "**bold** te", isComplete: false)
    await document.layout.waitForLayout()
    let start = try #require(document.layout.textStart)
    let end = try #require(document.layout.textEnd)
    document.update(text: "**bold** text that arrives", isComplete: false)
    #expect(document.layout.text(from: start, to: end) == "bold te")
    let html = document.layout.excerpt(from: start, to: end)?.html()
    #expect(html == DocumentExcerpt.opening + "<strong>bold</strong> te")
}

@MainActor
@Test("Copied HTML keeps the tags of text beside an image in a font that the core refuses")
func copiedHTMLKeepsTheTagsOfTextInARefusedFont() async throws {
    var style = TextSize.standard.style
    style.body.font = try refusedFont()
    let document = DocumentStorage(width: LayoutSample.width, style: style)
    document.layout.setImageRenderer(ImageRenderer(BoxRenderer()))
    document.update(text: "**bold** ![a cat](/cat.png)", isComplete: true)
    await document.layout.waitForLayout()
    let start = try #require(document.layout.textStart)
    let end = try #require(document.layout.textEnd)
    let html = document.layout.excerpt(from: start, to: end)?.html()
    #expect(html == DocumentExcerpt.opening + "<strong>bold</strong> a cat")
}
