import Foundation
import RepositoryRules
import Testing

@Suite("Public text")
struct PublicTextTests {
    static let company = "rork-markdown".prefix(4).capitalized

    static let rejected = [
        Sample(
            name: "The company name, a workspace link and a home directory",
            text:
                "See the \(company) notes at https://team.slack.com/archives/C1 and /Users/someone/a.md.",
            lines: [1, 1, 1]
        ),
        Sample(
            name: "The company name in an identifier",
            text: "Call use\(company)().",
            lines: [1]
        ),
        Sample(
            name: "The organisation alone",
            text: "See \(company.lowercased())ai/notes.",
            lines: [1]
        ),
        Sample(
            name: "A Slack workspace",
            text: "See https://team.slack.com/archives/C1.",
            lines: [1]
        ),
        Sample(name: "A Slack message link", text: "See slack.com/archives/C1/p1.", lines: [1]),
        Sample(
            name: "A Sentry organisation",
            text: "See https://example.sentry.io/issues/1.",
            lines: [1]
        ),
        Sample(
            name: "A Linear workspace page",
            text: "See https://linear.app/example/settings/members.",
            lines: [1]
        ),
        Sample(name: "A Linear issue", text: "See linear.app/example/issue/EX-1.", lines: [1]),
        Sample(
            name: "A Google document",
            text: "See https://docs.google.com/document/d/1.",
            lines: [1]
        ),
        Sample(
            name: "A Notion page",
            text: "See notion.so/Plan-0123456789abcdef0123456789abcdef.",
            lines: [1]
        ),
        Sample(
            name: "A Windows home directory",
            text: #"Open C:\Users\someone\notes.md."#,
            lines: [1]
        ),
        Sample(name: "A Linux home directory", text: "Open /home/someone/notes.md.", lines: [1]),
        Sample(name: "A home directory itself", text: "Run pwd in /Users/example", lines: [1]),
        Sample(name: "A file URL", text: "See file:///Users/example/Notes.md.", lines: [1]),
        Sample(
            name: "A Codex conversation",
            text: "See codex://threads/0199a1b2-c3d4.",
            lines: [1]
        ),
        Sample(
            name: "A ChatGPT conversation",
            text: "See https://chatgpt.com/c/0199a1b2.",
            lines: [1]
        ),
        Sample(
            name: "A conversation in a GPT",
            text: "See chatgpt.com/g/g-abc/c/0199a1b2.",
            lines: [1]
        ),
        Sample(
            name: "A Claude conversation",
            text: "See https://claude.ai/chat/0199a1b2.",
            lines: [1]
        ),
        Sample(name: "An agent thread ID", text: "Started in thr_abc123def.", lines: [1]),
        Sample(name: "An agent thread mention", text: "Started in @thread:abc.", lines: [1]),
        Sample(
            name: "An agent thread ID in a file name",
            text: "Read thr_abc123def.md.",
            lines: [1]
        ),

    ]

    static let accepted = [
        Sample(
            name: "The package, the fork and public documentation",
            text: "See rork-markdown and the rorkai/enriched-markdown-ios fork at "
                + "https://github.com/rorkai/enriched-markdown-ios."
        ),
        Sample(
            name: "The library's own names",
            text: "Import RorkMarkdown from https://github.com/rorkai/rork-markdown."
        ),
        Sample(
            name: "Public pages of the same services",
            text: "Read https://api.slack.com/methods, https://docs.sentry.io/platforms/apple/, "
                + "https://linear.app/docs and https://www.figma.com/pricing."
        ),
        Sample(
            name: "A workspace name inside another host's path",
            text: "Read https://example.org/guides/team.slack.com for the guide."
        ),
        Sample(name: "A repository path", text: "Open Docs/Writing.md and Users/Guide.md."),
        Sample(name: "The same letters inside a word", text: "let errorKind = error.kind"),
        Sample(
            name: "A Users directory inside a repository path or a URL",
            text: "Open Examples/Users/Profiles/View.swift and https://example.com/Users/profile."
        ),
        Sample(
            name: "Shared conversations",
            text: "Read https://chatgpt.com/share/0199a1b2 and https://claude.ai/share/0199a1b2."
        ),
    ]

    @Test("Rejects private names, links and paths", arguments: rejected)
    func rejects(_ sample: Sample) {
        #expect(PublicText.problems(in: sample.text).count == sample.lines.count)
    }

    @Test("Accepts public names, links and paths", arguments: accepted)
    func accepts(_ sample: Sample) {
        #expect(PublicText.problems(in: sample.text).isEmpty)
    }

    @Test(
        "Rejects credit to a tool and talk about who asked",
        arguments: [
            "Co-Authored-By: Claude <noreply@anthropic.com>",
            "Co-authored-by: claude.ai <bot@example.com>",
            "Generated with Claude Code.",
            "This adds rendering, as requested.",
            "As discussed in the meeting, this adds rendering.",
            "The user asked for rendering.",
        ]
    )
    func rejectsAuthorship(_ line: String) {
        #expect(PublicText.authorshipProblems(in: line).count == 1)
    }

    @Test(
        "Accepts the same words when they describe the change",
        arguments: [
            "fix: render 🤖 in a heading",
            "As discussed in the CommonMark specification, both forms match.",
            "Signed-off-by: Example Author <author@example.com>",
        ]
    )
    func acceptsAuthorship(_ line: String) {
        #expect(PublicText.authorshipProblems(in: line).isEmpty)
    }

    @Test("CI reads a stored message whole, and the hook reads it down to the scissors")
    func storedCommitMessage() {
        let message = """
            fix: a heading keeps its size

            # Notes in /Users/example/notes
            # ------------------------ >8 ------------------------
            See /Users/example/draft.md.
            """
        let stored = CommitMessage.findings(message: message, path: "commit", publicOnly: true)
        let template = CommitMessage.findings(
            message: message,
            path: "commit",
            isEditorTemplate: true,
            publicOnly: true
        )
        #expect(stored.map(\.line) == [3, 5])
        #expect(template.map(\.line) == [3])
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
            "Notes in /Users/example/notes"
        )
        let commits = try temporary.repository.commits(in: ["main~1..feature"])
        let findings = commits.flatMap {
            CommitMessage.findings(message: $0.message, path: "commit \($0.id)")
        }
        #expect(commits.count == 3)
        #expect(findings.map(\.line) == [3])
    }

    @Test("A private detail that one commit adds and a later commit removes is still found")
    func commitHistory() throws {
        let temporary = try TemporaryRepository()
        try temporary.write("One line.\n", to: "README.md")
        try temporary.git("add", ".")
        try temporary.git("commit", "--quiet", "-m", "docs: start")
        try temporary.write("Notes in /Users/example/notes\n", to: "Notes.md")
        try temporary.git("add", ".")
        try temporary.git("commit", "--quiet", "-m", "docs: add notes")
        try temporary.git("rm", "--quiet", "Notes.md")
        try temporary.git("commit", "--quiet", "-m", "docs: drop notes")
        let added = try temporary.git("rev-parse", "--short", "HEAD~1")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let repository = temporary.repository
        #expect(repository.publicFindings(in: try repository.trackedFiles(matching: [])).isEmpty)
        let findings = try repository.publicFindings(inCommits: ["main"])
        #expect(findings.map(\.path) == ["\(added):Notes.md"])
        #expect(findings.map(\.line) == [1])
    }

    @Test("A text file that is not UTF-8 fails, and a binary asset does not")
    func unreadableText() throws {
        let temporary = try TemporaryRepository()
        let utf16 = try #require("See /Users/example/notes.".data(using: .utf16))
        try temporary.write("", to: "Tests/Fixtures/.keep")
        try temporary.write(utf16, to: "Tests/Fixtures/example.md")
        try temporary.write(Data([0x89, 0x50, 0x4E, 0x47, 0x00]), to: "Tests/Fixtures/image.png")
        try temporary.git("add", ".")
        let repository = temporary.repository
        let findings = repository.publicFindings(in: try repository.trackedFiles(matching: []))
        #expect(findings.map(\.path) == ["Tests/Fixtures/example.md"])
    }

    @Test("A symbolic link is checked by the target Git stores, and a NUL byte is still text")
    func symbolicLinkAndNul() throws {
        let temporary = try TemporaryRepository()
        try FileManager.default.createSymbolicLink(
            atPath: temporary.url.appending(path: "notes").path,
            withDestinationPath: "/Users/someone/notes"
        )
        try temporary.write("Null \u{0} byte.\n", to: "Tests/Fixtures/nul.md")
        try temporary.git("add", ".")
        let repository = temporary.repository
        let findings = repository.publicFindings(in: try repository.trackedFiles(matching: []))
        #expect(findings.map(\.path) == ["notes"])
    }

    @Test("A path is checked as well as the contents")
    func paths() {
        let findings = Repository().publicFindings(in: ["Docs/thr_abc123def.md"])
        #expect(findings.map(\.line) == [1, 1])
    }

    @Test("The description's raw text is checked, hidden parts included")
    func rawDescription() {
        let body = """
            The change is done.

            <!-- /Users/example/notes -->

            ## Problem

            See /Users/example/draft.md for the plan.
            """
        let findings = PullRequest.findings(title: "fix: a", body: body, publicOnly: true)
        #expect(findings.map(\.line) == [3, 7])
    }
}
