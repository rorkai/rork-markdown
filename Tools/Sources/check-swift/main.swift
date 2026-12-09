import Foundation
import RepositoryRules

func run(_ arguments: [String]) throws -> Int32 {
    let paths = arguments.isEmpty ? try Repository.trackedFiles(matching: ["*.swift"]) : arguments
    var findings: [Finding] = []
    for path in paths {
        guard let source = Repository.text(at: path) else {
            Repository.printError("\(path) cannot be read as UTF-8 text.")
            return 2
        }
        findings += SwiftComments.findings(in: source, path: path)
    }
    return Repository.report(findings, checked: "\(paths.count) Swift files")
}

do {
    exit(try run(Array(CommandLine.arguments.dropFirst())))
} catch {
    Repository.printError("\(error)")
    exit(2)
}
