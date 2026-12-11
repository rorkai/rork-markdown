import Foundation
import RepositoryRules
import SwiftRules

let usage = """
    Usage: check-swift [--root <directory>] [--documentation <file>] [paths...]

    Checks comments, doc comments and public documentation in Swift files. Defaults to every
    tracked .swift file. --root reads file contents from another directory, such as the snapshot
    of the index that the pre-commit hook passes. --documentation writes the Markdown of every doc
    comment to a file for `cargo xtask doc-comments`, which checks its prose.
    """

func run(_ arguments: [String]) throws -> Int32 {
    var paths: [String] = []
    var root = "."
    var documentation: String?
    var rest = arguments[...]
    while let argument = rest.popFirst() {
        if argument == "--root" || argument == "--documentation" {
            guard let value = rest.popFirst() else {
                Repository.printError(usage)
                return 2
            }
            if argument == "--root" {
                root = value
            } else {
                documentation = value
            }
        } else {
            paths.append(argument)
        }
    }
    let repository = Repository(root: root)
    if paths.isEmpty {
        paths = try repository.trackedFiles(matching: ["*.swift"])
    }
    var findings: [Finding] = []
    var records = ""
    for path in paths {
        switch repository.text(of: path) {
        case .success(let source):
            let result = SwiftSource.check(source, path: path)
            findings += result.findings
            for docComment in result.docComments {
                records += "\(path)\0\(docComment.line)\0\(docComment.markdown)\0"
            }
        case .failure(let finding):
            findings.append(finding)
        }
    }
    if let documentation {
        try Data(records.utf8).write(to: URL(fileURLWithPath: documentation))
    }
    return Repository.report(findings, checked: "\(paths.count) Swift files")
}

do {
    exit(try run(Array(CommandLine.arguments.dropFirst())))
} catch {
    Repository.printError("\(error)")
    exit(2)
}
