import RepositoryRules
import Testing

@Suite("Pull request title and description")
struct PullRequestTests {
    static let goodBody = """
        One sentence says what this pull request does, measured as 1 of 1.

        ## Problem

        A problem.

        ## Solution

        A solution.

        ## Verification

        | Run | Result |
        | --- | --- |
        | Samples | Pass |
        """

    @Test("Accepts a title and description in the required shape")
    func accepts() {
        #expect(
            PullRequest.findings(title: "fix: render 🤖 in a heading", body: Self.goodBody).isEmpty
        )
    }

    @Test("Accepts a two-sentence summary and a Notes section")
    func acceptsNotes() {
        let body =
            Self.goodBody.replacing("measured as 1 of 1.", with: "measured as 1 of 1. It is small.")
            + "\n\n## Notes\n\n- A follow-up.\n- A known limit."
        #expect(PullRequest.findings(title: "fix: a heading keeps its size", body: body).isEmpty)
    }

    @Test("Reads a description with Windows line endings")
    func windowsLineEndings() {
        let body = Self.goodBody.replacing("\n", with: "\r\n")
        #expect(PullRequest.findings(title: "fix: a heading keeps its size", body: body).isEmpty)
    }

    @Test("Rejects a title without a type and other headings")
    func rejectsShape() {
        let body = """
            Adds rendering.

            ## Summary

            This adds rendering.
            """
        let findings = PullRequest.findings(title: "Added rendering.", body: body)
        #expect(findings.map(\.path) == ["title", "body"])
        #expect(findings.map(\.line) == [1, 3])
    }

    @Test("Rejects the earlier Change, Testing and Known issues headings")
    func rejectsEarlierHeadings() {
        let body = """
            One sentence says what this pull request does.

            ## Problem

            A problem.

            ## Change

            A change.

            ## Testing

            A run.

            ## Known issues

            None.
            """
        let findings = PullRequest.findings(title: "fix: a heading keeps its size", body: body)
        #expect(findings.map(\.line) == [3])
    }

    @Test("Rejects sections that hold nothing a reader can see")
    func rejectsHiddenContent() {
        let body = """
            The change is done. It is measured below. Then it shipped.

            ## Problem

            <!-- What went wrong or was missing, and for whom? -->

            ```
            ```

            ## Solution

            ```
            ```

            ## Verification

            <details><summary>Logs</summary>

            Everything passed.

            </details>

            ## Notes

            <!-- None. -->
            """
        let findings = PullRequest.findings(title: "fix: a heading keeps its size", body: body)
        #expect(findings.map(\.line) == [1, 3, 10, 17, 23])
    }

    @Test("Rejects bold in the summary and bold run-in labels")
    func rejectsBold() {
        let body = Self.goodBody
            .replacing("measured as 1 of 1.", with: "measured as **1 of 1**.")
            .replacing("A solution.", with: "**With a cache** the run is faster.")
        let findings = PullRequest.findings(title: "fix: a heading keeps its size", body: body)
        #expect(findings.map(\.line) == [1, 9])
    }

    @Test("Caps a section's list at three items")
    func capsListItems() {
        let list = (1...4).map { "- Item \($0)." }.joined(separator: "\n")
        let body = Self.goodBody.replacing("A solution.", with: list)
        let findings = PullRequest.findings(title: "fix: a heading keeps its size", body: body)
        #expect(findings.map(\.line) == [7])
    }

    @Test("Counts prose and leaves code blocks out of the word limit")
    func countsProseOnly() {
        func prose(_ sentences: Int) -> String {
            Array(repeating: "The renderer keeps every word.", count: sentences)
                .joined(separator: " ")
        }
        let code = Array(repeating: "let value = 1", count: 20).joined(separator: "\n")
        let title = "fix: a heading keeps its size"
        let withCode = Self.goodBody.replacing(
            "A solution.",
            with: "\(prose(30))\n\n```\n\(code)\n```"
        )
        let withProse = Self.goodBody.replacing("A solution.", with: prose(37))
        #expect(PullRequest.findings(title: title, body: withCode).isEmpty)
        let findings = PullRequest.findings(title: title, body: withProse)
        #expect(findings.map(\.line) == [1])
        #expect(findings.first?.message.hasPrefix("The description is") == true)
    }

    @Test("Caps the lines that code blocks hold")
    func capsCodeLines() {
        let code = Array(repeating: "ok", count: 21).joined(separator: "\n")
        let body = Self.goodBody.replacing("A solution.", with: "A solution.\n\n```\n\(code)\n```")
        let findings = PullRequest.findings(title: "fix: a heading keeps its size", body: body)
        #expect(findings.map(\.line) == [11])
    }

    @Test("Caps code blocks inside lists and block quotes as well")
    func capsNestedCode() {
        let code = Array(repeating: "ok", count: 11).joined(separator: "\n")
        let listed = "- A solution.\n\n  ```\n  " + code.replacing("\n", with: "\n  ") + "\n  ```"
        let quoted = "> ```\n> " + code.replacing("\n", with: "\n> ") + "\n> ```"
        let body = Self.goodBody.replacing("A solution.", with: "\(listed)\n\n\(quoted)")
        let findings = PullRequest.findings(title: "fix: a heading keeps its size", body: body)
        #expect(findings.map(\.line) == [11])
    }
}
