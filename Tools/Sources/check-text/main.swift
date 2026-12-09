import Foundation
import RepositoryRules

let usage = """
    Usage: check-text <command> [paths...]

    Commands:
      markdown [paths...]      Check prose in Markdown files. Defaults to every tracked .md file.
      public [paths...]        Check every tracked file for private context.
      comments [paths...]      Check YAML, shell scripts and Makefiles for comments.
      all                      Run markdown, public and comments over the repository.
      pull-request             Check a pull request title and description. Pass --title and
                               --body-file, or set PULL_REQUEST_TITLE and PULL_REQUEST_BODY.
      commit-message <file>    Check a commit message, as the commit-msg hook does.
    """

func files(_ paths: [String], default pathspecs: [String]) throws -> [String] {
    paths.isEmpty ? try Repository.trackedFiles(matching: pathspecs) : paths
}

func markdownFindings(_ paths: [String]) -> [Finding] {
    paths.flatMap { path in
        Markdown.lines(of: Repository.text(at: path) ?? "")
            .filter { $0.kind == .prose }
            .flatMap { line in
                Prose.problems(
                    in: line.text,
                    kind: .markdown,
                    startsParagraph: line.startsParagraph
                )
                .map { Finding(path: path, line: line.number, message: $0) }
            }
    }
}

func publicFindings(_ paths: [String]) -> [Finding] {
    paths.filter { $0 != PublicText.rulesPath }.flatMap { path in
        let lines = (Repository.text(at: path) ?? "").split(
            separator: "\n",
            omittingEmptySubsequences: false
        )
        return lines.enumerated().flatMap { index, line in
            PublicText.problems(in: String(line)).map {
                Finding(path: path, line: index + 1, message: $0)
            }
        }
    }
}

func commentFindings(_ paths: [String]) -> [Finding] {
    paths.flatMap { path in
        ScriptComments.disallowedCommentLines(in: Repository.text(at: path) ?? "")
            .map { Finding(path: path, line: $0, message: ScriptComments.message) }
    }
}

let markdownPathspecs = ["*.md"]
let publicPathspecs = ["."]
let commentPathspecs = ["*.yml", "*.yaml", "*.sh", "Makefile", "*/Makefile", ".githooks/*"]

func option(_ name: String, in arguments: [String]) -> String? {
    guard let index = arguments.firstIndex(of: name), arguments.indices.contains(index + 1) else {
        return nil
    }
    return arguments[index + 1]
}

func run(_ arguments: [String]) throws -> Int32 {
    guard let command = arguments.first else {
        Repository.printError(usage)
        return 2
    }
    let rest = Array(arguments.dropFirst())
    switch command {
    case "markdown":
        let paths = try files(rest, default: markdownPathspecs)
        return Repository.report(markdownFindings(paths), checked: "\(paths.count) Markdown files")
    case "public":
        let paths = try files(rest, default: publicPathspecs)
        return Repository.report(publicFindings(paths), checked: "\(paths.count) files")
    case "comments":
        let paths = try files(rest, default: commentPathspecs)
        return Repository.report(
            commentFindings(paths),
            checked: "\(paths.count) YAML, shell and Make files"
        )
    case "all":
        let markdown = try files([], default: markdownPathspecs)
        let all = try files([], default: publicPathspecs)
        let scripts = try files([], default: commentPathspecs)
        let findings = markdownFindings(markdown) + publicFindings(all) + commentFindings(scripts)
        return Repository.report(findings, checked: "\(all.count) files")
    case "pull-request":
        let environment = ProcessInfo.processInfo.environment
        let title = option("--title", in: rest) ?? environment["PULL_REQUEST_TITLE"]
        let body =
            try option("--body-file", in: rest).map {
                try String(contentsOfFile: $0, encoding: .utf8)
            }
            ?? environment["PULL_REQUEST_BODY"]
        guard let title, let body else {
            Repository.printError(usage)
            return 2
        }
        return Repository.report(
            PullRequest.findings(title: title, body: body),
            checked: "the pull request title and description"
        )
    case "commit-message":
        guard let path = rest.first else {
            Repository.printError(usage)
            return 2
        }
        let message = try String(contentsOfFile: path, encoding: .utf8)
        return Repository.report(
            CommitMessage.findings(message: message, path: "commit message"),
            checked: "the commit message"
        )
    default:
        Repository.printError(usage)
        return 2
    }
}

do {
    exit(try run(Array(CommandLine.arguments.dropFirst())))
} catch {
    Repository.printError("\(error)")
    exit(2)
}
