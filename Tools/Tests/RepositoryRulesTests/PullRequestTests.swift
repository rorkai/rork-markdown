import RepositoryRules
import Testing

@Suite("Pull request title and description")
struct PullRequestTests {
    static let goodBody = """
        One sentence says what is different, measured as 1 of 1.

        ## Problem

        A problem.

        ## Change

        A change.

        ## Testing

        | Run | Result |
        | --- | --- |
        | Samples | Pass |

        As discussed in the CommonMark specification, both forms match. See
        https://api.slack.com/methods and https://docs.sentry.io/platforms/apple/.

        ## Known issues

        None.
        """

    @Test("Accepts a title and description in the required shape")
    func accepts() {
        #expect(
            PullRequest.findings(title: "fix: render 🤖 in a heading", body: Self.goodBody).isEmpty
        )
    }

    @Test("Reads a description with Windows line endings")
    func windowsLineEndings() {
        let body = Self.goodBody.replacing("\n", with: "\r\n")
        #expect(PullRequest.findings(title: "fix: a heading keeps its size", body: body).isEmpty)
    }

    @Test("Rejects a title without a type, other headings and a request")
    func rejectsShape() {
        let body = """
            Adds rendering.

            ## Summary

            This adds rendering, as requested.
            """
        let findings = PullRequest.findings(title: "Added rendering.", body: body)
        #expect(findings.map(\.path) == ["title", "body", "body"])
        #expect(findings.map(\.line) == [1, 3, 5])
    }

    @Test("Rejects sections that hold nothing a reader can see")
    func rejectsHiddenContent() {
        let body = """
            The change is done. It is measured below.

            ## Problem

            <!-- What was wrong, and how would someone notice? -->

            ```
            ```

            ## Change

            ```
            ```

            ## Testing

            <details><summary>Logs</summary>

            Everything passed.

            </details>

            ## Known issues

            <!-- None. -->
            """
        let findings = PullRequest.findings(title: "fix: a heading keeps its size", body: body)
        #expect(findings.map(\.line) == [1, 3, 10, 17, 23])
    }

    @Test("Counts code blocks in the word limit")
    func countsCode() {
        let prose = Array(repeating: "The renderer keeps every word.", count: 36)
            .joined(separator: " ")
        let code = Array(repeating: "let value = 1", count: 20).joined(separator: "\n")
        let title = "fix: a heading keeps its size"
        let withoutCode = Self.goodBody.replacing("A change.", with: prose)
        let withCode = Self.goodBody.replacing("A change.", with: "\(prose)\n\n```\n\(code)\n```")
        #expect(PullRequest.findings(title: title, body: withoutCode).isEmpty)
        let findings = PullRequest.findings(title: title, body: withCode)
        #expect(findings.map(\.line) == [1])
        #expect(findings.first?.message.hasPrefix("The description is") == true)
    }

    @Test("Caps the lines that code blocks hold")
    func capsCodeLines() {
        let code = Array(repeating: "ok", count: 21).joined(separator: "\n")
        let body = Self.goodBody.replacing("A change.", with: "A change.\n\n```\n\(code)\n```")
        let findings = PullRequest.findings(title: "fix: a heading keeps its size", body: body)
        #expect(findings.map(\.line) == [11])
    }

    @Test("Caps code blocks inside lists and block quotes as well")
    func capsNestedCode() {
        let code = Array(repeating: "ok", count: 11).joined(separator: "\n")
        let listed = "- A change.\n\n  ```\n  " + code.replacing("\n", with: "\n  ") + "\n  ```"
        let quoted = "> ```\n> " + code.replacing("\n", with: "\n> ") + "\n> ```"
        let body = Self.goodBody.replacing("A change.", with: "\(listed)\n\n\(quoted)")
        let findings = PullRequest.findings(title: "fix: a heading keeps its size", body: body)
        #expect(findings.map(\.line) == [11])
    }

    @Test("A bot's description gets only the public-text rules")
    func botDescription() {
        let body = """
            Bumps the actions group with 1 update: [checkout](https://github.com/actions/checkout).

            <details>
            <summary>Release notes</summary>
            Updates `actions/checkout` from 7.0.0 to 7.0.1.
            </details>
            """
        let title = "Bump actions/checkout from 7.0.0 to 7.0.1"
        #expect(PullRequest.findings(title: title, body: body, publicOnly: true).isEmpty)
        #expect(!PullRequest.findings(title: title, body: body).isEmpty)
    }
}
