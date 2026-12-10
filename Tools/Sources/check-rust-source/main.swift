import Foundation
import RepositoryRules
import RustRules

let usage = """
    Usage: check-rust-source [--root <directory>] [paths...]

    Checks comments and rustdoc in Rust files. Defaults to every tracked .rs file. --root reads
    file contents from another directory, such as the snapshot of the index that the pre-commit
    hook passes.
    """

func run(_ arguments: [String]) throws -> Int32 {
    var paths: [String] = []
    var root = "."
    var rest = arguments[...]
    while let argument = rest.popFirst() {
        if argument == "--root" {
            guard let value = rest.popFirst() else {
                Repository.printError(usage)
                return 2
            }
            root = value
        } else {
            paths.append(argument)
        }
    }
    let repository = Repository(root: root)
    if paths.isEmpty {
        paths = try repository.trackedFiles(matching: ["*.rs"])
    }
    var findings: [Finding] = []
    for path in paths {
        switch repository.text(of: path) {
        case .success(let source):
            findings += RustSource.findings(in: source, path: path)
        case .failure(let finding):
            findings.append(finding)
        }
    }
    return Repository.report(
        findings,
        checked: paths.count == 1 ? "1 Rust file" : "\(paths.count) Rust files"
    )
}

do {
    exit(try run(Array(CommandLine.arguments.dropFirst())))
} catch {
    Repository.printError("\(error)")
    exit(2)
}
