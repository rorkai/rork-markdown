import Foundation
import RepositoryRules

let usage = """
    Usage: check-text <command> [options] [arguments...]

    Commands:
      markdown [paths...]       Check prose in Markdown files. Defaults to every tracked .md file
                                outside Fixtures directories.
      public [paths...]         Check tracked files and their paths for private context.
      all                       Run markdown and public over the repository.
      pull-request              Check a pull request title and description. Pass --title and
                                --body-file, or set PULL_REQUEST_TITLE and PULL_REQUEST_BODY.
      commit-message <file>     Check a commit message, as the commit-msg hook does.
      commits <range>           Check the message of every commit in a range, such as
                                origin/main..HEAD.

    Options:
      --root <directory>        Read file contents from this directory instead of the working
                                tree. The pre-commit hook passes a snapshot of the index.
      --public-only             Apply only the public-text rules, for text a bot wrote.
    """

struct Arguments {
    var command: String
    var positional: [String] = []
    var options: [String: String] = [:]
    var flags: Set<String> = []

    init?(_ arguments: [String]) {
        guard let command = arguments.first else {
            return nil
        }
        self.command = command
        var rest = arguments.dropFirst()
        while let argument = rest.popFirst() {
            switch argument {
            case "--root", "--title", "--body-file":
                guard let value = rest.popFirst() else {
                    return nil
                }
                options[argument] = value
            case "--public-only":
                flags.insert(argument)
            default:
                positional.append(argument)
            }
        }
    }
}

let markdownPathspecs = ["*.md", ":(exclude,glob)**/Fixtures/**"]

func markdownFindings(_ paths: [String], in repository: Repository) -> [Finding] {
    paths.flatMap { path -> [Finding] in
        switch repository.text(of: path) {
        case .success(let text):
            let document = MarkdownText.document(parsing: text, allowsFrontMatter: true)
            return Prose.findings(
                in: MarkdownText.proseBlocks(in: document),
                kind: .markdown,
                path: path
            )
        case .failure(let finding):
            return [finding]
        }
    }
}

func publicFindings(_ paths: [String], in repository: Repository) -> [Finding] {
    paths.flatMap { path -> [Finding] in
        var findings = PublicText.problems(in: path).map {
            Finding(path: path, line: 1, message: "The path of this file breaks a rule. \($0)")
        }
        guard path != PublicText.rulesPath else {
            return findings
        }
        switch repository.contents(of: path) {
        case .text(let text):
            for (index, line) in text.lines.enumerated() {
                findings += PublicText.problems(in: line).map {
                    Finding(path: path, line: index + 1, message: $0)
                }
            }
        case .binary:
            break
        case .missing:
            findings.append(
                Finding(path: path, line: 1, message: "The file does not exist or cannot be read.")
            )
        }
        return findings
    }
}

func run(_ arguments: Arguments) throws -> Int32 {
    let repository = Repository(root: arguments.options["--root"] ?? ".")
    let publicOnly = arguments.flags.contains("--public-only")
    func files(default pathspecs: [String]) throws -> [String] {
        arguments.positional.isEmpty
            ? try repository.trackedFiles(matching: pathspecs) : arguments.positional
    }
    switch arguments.command {
    case "markdown":
        let paths = try files(default: markdownPathspecs)
        return Repository.report(
            markdownFindings(paths, in: repository),
            checked: "\(paths.count) Markdown files"
        )
    case "public":
        let paths = try files(default: ["."])
        return Repository.report(
            publicFindings(paths, in: repository),
            checked: "\(paths.count) files"
        )
    case "all":
        let markdown = try repository.trackedFiles(matching: markdownPathspecs)
        let all = try repository.trackedFiles(matching: ["."])
        let findings =
            markdownFindings(markdown, in: repository) + publicFindings(all, in: repository)
        return Repository.report(findings, checked: "\(all.count) files")
    case "pull-request":
        let environment = ProcessInfo.processInfo.environment
        let title = arguments.options["--title"] ?? environment["PULL_REQUEST_TITLE"]
        let body =
            try arguments.options["--body-file"].map {
                try String(contentsOfFile: $0, encoding: .utf8)
            }
            ?? environment["PULL_REQUEST_BODY"]
        guard let title, let body else {
            Repository.printError(usage)
            return 2
        }
        return Repository.report(
            PullRequest.findings(title: title, body: body, publicOnly: publicOnly),
            checked: "the pull request title and description"
        )
    case "commit-message":
        guard let path = arguments.positional.first else {
            Repository.printError(usage)
            return 2
        }
        let message = try String(contentsOfFile: path, encoding: .utf8)
        return Repository.report(
            CommitMessage.findings(
                message: message,
                path: "commit message",
                publicOnly: publicOnly
            ),
            checked: "the commit message"
        )
    case "commits":
        guard let range = arguments.positional.first else {
            Repository.printError(usage)
            return 2
        }
        let commits = try Repository.commits(in: range)
        let findings = commits.flatMap {
            CommitMessage.findings(
                message: $0.message,
                path: "commit \($0.id)",
                publicOnly: publicOnly
            )
        }
        return Repository.report(findings, checked: "\(commits.count) commit messages")
    default:
        Repository.printError(usage)
        return 2
    }
}

guard let arguments = Arguments(Array(CommandLine.arguments.dropFirst())) else {
    Repository.printError(usage)
    exit(2)
}
do {
    exit(try run(arguments))
} catch {
    Repository.printError("\(error)")
    exit(2)
}
