import RepositoryRules
import Testing

@Suite("Commit messages")
struct CommitMessageTests {
    static let rejected = [
        Sample(
            name: "A subject without a type and a semicolon in the body",
            text: """
                Added rendering.

                This adds rendering; it is fast.
                """,
            lines: [1, 3]
        ),
        Sample(
            name: "A semicolon in the subject and a label in the body",
            text: """
                fix: preserve spaces; skip wrapping

                The default wrapped lines at the view width.

                Reason: we changed the default.
                """,
            lines: [1, 5]
        ),
        Sample(
            name: "A body that starts on the second line",
            text: """
                fix: a heading keeps its size
                The size came from the wrong style.
                """,
            lines: [2]
        ),
        Sample(
            name: "A trailer token before the last paragraph",
            text: """
                fix: a heading keeps its size

                Signed-off-by: Example Author <author@example.com>

                The size came from the wrong style.
                """,
            lines: [3]
        ),
    ]

    static let accepted = [
        Sample(
            name: "A subject and a body in sentences",
            text: """
                feat: a heading renders at its Dynamic Type size

                Headings used a fixed point size, so they did not grow with the text
                size setting. They now use the text style of their level.
                """
        ),
        Sample(
            name: "Code in a fence and a trailer",
            text: """
                fix: a table cell keeps its link on the first tap

                The example below used to fail the prose check.

                ```swift
                let a = "a;b"
                ```

                Signed-off-by: Example Author <author@example.com>
                """
        ),
        Sample(name: "A scope with capital letters", text: "fix(iOS): a heading keeps its size\n"),
        Sample(
            name: "A merge subject that Git wrote",
            text: "Merge branch 'main' into feature\n"
        ),
    ]

    @Test("Rejects a message that breaks a rule", arguments: rejected)
    func rejects(_ sample: Sample) {
        let findings = CommitMessage.findings(message: sample.text, path: "commit message")
        #expect(findings.map(\.line) == sample.lines)
    }

    @Test("Accepts a message that follows the rules", arguments: accepted)
    func accepts(_ sample: Sample) {
        #expect(CommitMessage.findings(message: sample.text, path: "commit message").isEmpty)
    }

    @Test("The commit-msg hook ignores the lines Git removes from the editor template")
    func editorTemplate() {
        let message = """
            fix: a heading keeps its size

            # Please enter the commit message; lines starting with '#' are ignored.
            # ------------------------ >8 ------------------------
            Status: everything below the scissors line is dropped; Git never stores it.
            """
        #expect(
            CommitMessage.findings(message: message, path: "message", isEditorTemplate: true)
                .isEmpty
        )
        #expect(!CommitMessage.findings(message: message, path: "message").isEmpty)
    }

    @Test("A merge commit in the range is checked")
    func mergeCommit() throws {
        let temporary = try TemporaryRepository()
        try temporary.write("A\n", to: "a.txt")
        try temporary.git("add", ".")
        try temporary.git("commit", "--quiet", "-m", "feat: a")
        try temporary.git("switch", "--quiet", "-c", "feature")
        try temporary.write("B\n", to: "b.txt")
        try temporary.git("add", ".")
        try temporary.git("commit", "--quiet", "-m", "feat: b")
        try temporary.git("switch", "--quiet", "main")
        try temporary.write("C\n", to: "c.txt")
        try temporary.git("add", ".")
        try temporary.git("commit", "--quiet", "-m", "feat: c")
        try temporary.git("switch", "--quiet", "feature")
        try temporary.git(
            "merge",
            "--quiet",
            "--no-ff",
            "main",
            "-m",
            "Merge branch 'main' into feature",
            "-m",
            "The merge keeps both files; neither changes."
        )
        let commits = try temporary.repository.commits(in: ["main~1..feature"])
        let findings = commits.flatMap {
            CommitMessage.findings(message: $0.message, path: "commit \($0.id)")
        }
        #expect(commits.count == 3)
        #expect(findings.map(\.line) == [3])
    }
}
