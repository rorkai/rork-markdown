import Foundation

/// Reads files from the repository and reports findings the same way for every check.
package enum Repository {
    /// Returns the paths that Git tracks and that match one of the pathspecs, relative to the
    /// current directory.
    ///
    /// - Throws: ``RepositoryError/gitFailed(_:)`` when Git cannot list the files, such as outside
    ///   a repository.
    package static func trackedFiles(matching pathspecs: [String]) throws -> [String] {
        let process = Process()
        let output = Pipe()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments = ["git", "ls-files", "-z", "--"] + pathspecs
        process.standardOutput = output
        try process.run()
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else {
            throw RepositoryError.gitFailed(process.terminationStatus)
        }
        return String(decoding: data, as: UTF8.self)
            .split(separator: "\0")
            .map(String.init)
            .filter { !isDirectory($0) }
    }

    /// Returns the text of a file, or `nil` when it is a directory or is not valid UTF-8.
    package static func text(at path: String) -> String? {
        guard !isDirectory(path), let data = FileManager.default.contents(atPath: path) else {
            return nil
        }
        return String(data: data, encoding: .utf8)
    }

    /// Prints each finding, then a summary, and returns the exit status for the check.
    ///
    /// When the `GITHUB_ACTIONS` environment variable is `true`, each finding is also printed as a
    /// GitHub Actions error annotation so that it shows on the pull request.
    ///
    /// - Parameters:
    ///   - findings: The problems the check found.
    ///   - checked: What the check read, such as "12 Markdown files", for the summary.
    /// - Returns: `0` when there are no findings, otherwise `1`.
    package static func report(_ findings: [Finding], checked: String) -> Int32 {
        let annotate = ProcessInfo.processInfo.environment["GITHUB_ACTIONS"] == "true"
        for finding in findings {
            printError(finding.description)
            if annotate {
                let isFile = finding.path != "title" && finding.path != "body"
                let location = isFile ? "file=\(finding.path),line=\(finding.line)," : ""
                print("::error \(location)title=Repository check::\(escaped(finding.message))")
            }
        }
        if findings.isEmpty {
            print("No problems in \(checked).")
            return 0
        }
        printError("\(findings.count) problem\(findings.count == 1 ? "" : "s") in \(checked).")
        return 1
    }

    /// Writes a line to standard error.
    package static func printError(_ line: String) {
        FileHandle.standardError.write(Data((line + "\n").utf8))
    }

    private static func isDirectory(_ path: String) -> Bool {
        var isDirectory: ObjCBool = false
        return FileManager.default.fileExists(atPath: path, isDirectory: &isDirectory)
            && isDirectory.boolValue
    }

    private static func escaped(_ message: String) -> String {
        message
            .replacingOccurrences(of: "%", with: "%25")
            .replacingOccurrences(of: "\r", with: "%0D")
            .replacingOccurrences(of: "\n", with: "%0A")
    }
}

/// An error that stops a check before it can read the repository.
package enum RepositoryError: Error, CustomStringConvertible {
    /// `git ls-files` exited with this status.
    case gitFailed(Int32)

    package var description: String {
        switch self {
        case .gitFailed(let status):
            "git ls-files failed with exit status \(status). Run the check from inside the repository."
        }
    }
}
