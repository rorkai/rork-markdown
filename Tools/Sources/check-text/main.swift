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
      commits <revisions...>    Check every commit that the revisions select, such as
                                origin/main..HEAD. Checks each message, and checks each file
                                the commit adds or changes for private context.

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

func run(_ arguments: Arguments) throws -> Int32 {
    let repository = Repository(root: arguments.options["--root"] ?? ".")
    let publicOnly = arguments.flags.contains("--public-only")
    func files(default pathspecs: [String]) throws -> [String] {
        arguments.positional.isEmpty
            ? try repository.trackedFiles(matching: pathspecs) : arguments.positional
    }
    switch arguments.command {
    case "markdown":
        let paths = try files(default: Repository.markdownPathspecs)
        return Repository.report(
            repository.markdownFindings(in: paths),
            checked: "\(paths.count) Markdown files"
        )
    case "public":
        let paths = try files(default: ["."])
        return Repository.report(
            repository.publicFindings(in: paths),
            checked: "\(paths.count) files"
        )
    case "all":
        let markdown = try repository.trackedFiles(matching: Repository.markdownPathspecs)
        let all = try repository.trackedFiles(matching: ["."])
        let findings =
            repository.markdownFindings(in: markdown) + repository.publicFindings(in: all)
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
                isEditorTemplate: true,
                publicOnly: publicOnly
            ),
            checked: "the commit message"
        )
    case "commits":
        let revisions = arguments.positional
        guard !revisions.isEmpty else {
            Repository.printError(usage)
            return 2
        }
        let commits = try repository.commits(in: revisions)
        let messageFindings = commits.flatMap {
            CommitMessage.findings(
                message: $0.message,
                path: "commit \($0.id)",
                publicOnly: publicOnly
            )
        }
        let fileFindings = try repository.publicFindings(inCommits: revisions)
        return Repository.report(
            messageFindings + fileFindings,
            checked: commits.count == 1
                ? "1 commit and the files it changes"
                : "\(commits.count) commits and the files they change"
        )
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
