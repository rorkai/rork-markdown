import RepositoryRules
import Testing

@Suite("Prose rules in Markdown")
struct ProseTests {
    static let rejected = [
        Sample(
            name: "Notes in place of sentences",
            text: """
                # Sample

                The parser stops early; the rest is dropped.

                - **Fast:** renders in one pass
                - Streaming: append-only

                It is fast — really fast.
                """,
            lines: [3, 5, 6, 8]
        ),
        Sample(
            name: "Problems after a code span that looks like an HTML comment",
            text: """
                # Samples that hide real problems

                Writing the code span `<!--` used to hide what followed.

                This line chains two clauses; the checker must see it.

                ## Status

                Status: incomplete

                Result:\tincomplete
                """,
            lines: [5, 9, 11]
        ),
        Sample(
            name: "A thematic break that never closes is not front matter",
            text: """
                ---
                This looks like front matter but never closes.

                It is fast — really fast.
                """,
            lines: [4]
        ),
        Sample(
            name: "Prose below closed front matter",
            text: """
                ---
                title: Sample
                ---

                The parser stops early; the rest is dropped.
                """,
            lines: [5]
        ),
        Sample(
            name: "Spaced dashes and an en dash between words",
            text: """
                The parser stops - the rest is dropped.

                The parser stops -- the rest is dropped.

                The parser stops – the rest is dropped.

                Pages A–Z render.
                """,
            lines: [1, 3, 5, 7]
        ),
    ]

    static let accepted = [
        Sample(
            name: "Plain sentences",
            text: """
                # Sample

                The parser stops at the first invalid byte. The text after it is dropped.

                - Rendering takes one pass.
                - A streamed update only appends text.
                """
        ),
        Sample(
            name: "Code, links, quotations and other languages",
            text: """
                # Samples that read as prose

                An indented example stays code.

                    let value = "a; b"

                > ```swift
                > let text = "a;b"
                > ```

                ````md
                ```swift
                let inner = "x; y"
                ```
                ````

                A span like ``a`b; c`` stays code, and so does a span that `wraps
                lines; here` across lines.

                Read the [grammar](https://example.org/foo(bar);v) and the [local guide][local].

                [local]: ./docs/guide.md

                When a spec says “a; b”, preserve the delimiter.

                > Label: value

                The Greek question Πώς είσαι; ends with a semicolon.

                | Language | Question |
                | --- | --- |
                | Greek | Πώς είσαι; |

                **A useful term** occurs in this sentence.

                Sizes 1–16 render, and https://example.org/a;b stays a link.
                """
        ),
    ]

    @Test("Rejects prose that reads as notes", arguments: rejected)
    func rejects(_ sample: Sample) {
        #expect(markdownProblemLines(sample.text) == sample.lines)
    }

    @Test("Accepts plain prose", arguments: accepted)
    func accepts(_ sample: Sample) {
        #expect(markdownProblemLines(sample.text).isEmpty)
    }

    @Test("The README may open a list item with a bold phrase, and nothing else may")
    func readmeFeatureList() {
        let text = """
            - **Streaming first.** An update changes only the blocks it touches.
            - **Streaming:** An update changes only the blocks it touches.

            **Streaming first.** An update changes only the blocks it touches.
            """
        #expect(markdownProblemLines(text, kind: .readme) == [4])
        #expect(markdownProblemLines(text) == [1, 2, 4])
    }

    @Test("A Markdown file with Windows line endings reports the same lines")
    func windowsLineEndings() {
        let text = "# Sample\r\n\r\nThe parser stops early; the rest is dropped.\r\n"
        #expect(markdownProblemLines(text) == [3])
    }
}
