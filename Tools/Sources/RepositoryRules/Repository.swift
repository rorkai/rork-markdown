import Foundation

/// The files a check reads, and the way every check reports what it found.
///
/// Git lists the files, so the list is always what the index tracks. Their contents come from
/// ``root``, which is the working tree by default. The pre-commit hook points it at a snapshot of
/// the index, so the hook checks the bytes that Git is about to commit.
package struct Repository: Sendable {
    /// What a tracked file holds.
    package enum Contents: Sendable {
        /// UTF-8 text with its line endings unchanged, or the target of a symbolic link, which is the
        /// text Git stores for the link.
        case text(String)

        /// Bytes that are not UTF-8 text, such as an image or a UTF-16 file.
        case binary

        /// A path that does not name a readable file.
        case missing
    }

    /// A file as one commit left it.
    package struct CommittedFile: Sendable {
        /// The abbreviated ID of the commit.
        package var commit: String

        /// The path of the file relative to the repository root.
        package var path: String

        /// What the file holds in that commit.
        package var contents: Contents
    }

    /// The directory that Git commands run in.
    package var directory: String

    /// The directory that file contents are read from, relative to ``directory`` or absolute.
    package var root: String

    /// Creates a repository that runs Git in one directory and reads file contents from another.
    ///
    /// - Parameters:
    ///   - directory: The directory that Git commands run in.
    ///   - root: The directory that file contents are read from, relative to `directory` or
    ///     absolute.
    package init(directory: String = ".", root: String = ".") {
        self.directory = directory
        self.root = root
    }

    /// Returns the paths that Git tracks and that match one of the pathspecs, relative to the
    /// current directory.
    ///
    /// - Throws: ``RepositoryError/gitFailed(_:_:)`` when Git cannot list the files, such as
    ///   outside a repository.
    package func trackedFiles(matching pathspecs: [String]) throws -> [String] {
        try gitText(["ls-files", "-z", "--"] + pathspecs)
            .split(separator: "\0")
            .map(String.init)
            .filter { !isDirectory($0) }
    }

    /// Returns what the file at a path holds.
    package func contents(of path: String) -> Contents {
        if let target = try? FileManager.default.destinationOfSymbolicLink(
            atPath: location(of: path)
        ) {
            return .text(target)
        }
        guard !isDirectory(path),
            let data = FileManager.default.contents(atPath: location(of: path))
        else {
            return .missing
        }
        guard let text = String(data: data, encoding: .utf8) else {
            return .binary
        }
        return .text(text)
    }

    /// Returns the text of a file, or a finding that says why the file cannot be checked.
    package func text(of path: String) -> Result<String, Finding> {
        switch contents(of: path) {
        case .text(let text):
            return .success(text)
        case .binary:
            return .failure(Finding(path: path, line: 1, message: "The file is not UTF-8 text."))
        case .missing:
            return .failure(
                Finding(path: path, line: 1, message: "The file does not exist or cannot be read.")
            )
        }
    }

    /// Returns the commits that revisions select, oldest first, merge commits included.
    ///
    /// - Parameter revisions: Revisions that `git log` accepts, such as `["origin/main..HEAD"]` or
    ///   `["HEAD", "--not", "--remotes=origin"]`.
    /// - Returns: The abbreviated commit ID and the full message of each commit.
    /// - Throws: ``RepositoryError/gitFailed(_:_:)`` when Git cannot read the revisions.
    package func commits(in revisions: [String]) throws -> [(id: String, message: String)] {
        let fields = try gitText(
            ["log", "--no-show-signature", "-z", "--reverse", "--format=%h%x00%B"] + revisions + [
                "--"
            ]
        )
        .split(separator: "\0", omittingEmptySubsequences: false)
        .map(String.init)
        return stride(from: 0, to: fields.count - 1, by: 2).map { (fields[$0], fields[$0 + 1]) }
    }

    /// Returns each file that the selected commits add or change, as each commit left it.
    ///
    /// A merge commit lists the files that differ from its first parent. Deleted files are left
    /// out, and so are submodules, as ``trackedFiles(matching:)`` leaves them out.
    ///
    /// - Parameter revisions: Revisions that `git log` accepts, as in ``commits(in:)``.
    /// - Returns: The files, oldest commit first.
    /// - Throws: ``RepositoryError/gitFailed(_:_:)`` when Git cannot read the revisions.
    package func changedFiles(in revisions: [String]) throws -> [CommittedFile] {
        let commits = try gitText(
            ["log", "--no-show-signature", "--reverse", "--format=%H %h"] + revisions + ["--"]
        )
        .split(separator: "\n")
        .map { $0.split(separator: " ").map(String.init) }
        return try commits.flatMap { ids in
            let fields = try gitText([
                "diff-tree", "-r", "-z", "--root", "--no-renames", "--no-commit-id",
                "--diff-filter=d", "--diff-merges=first-parent", ids[0],
            ])
            .split(separator: "\0")
            .map(String.init)
            return try stride(from: 0, to: fields.count - 1, by: 2).compactMap {
                index -> CommittedFile? in
                let status = fields[index].split(separator: " ")
                guard status[1] != "160000" else {
                    return nil
                }
                let data = try git(["cat-file", "blob", String(status[3])])
                let contents = String(data: data, encoding: .utf8).map(Contents.text) ?? .binary
                return CommittedFile(commit: ids[1], path: fields[index + 1], contents: contents)
            }
        }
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
                let isFile =
                    !["title", "body"].contains(finding.path) && !finding.path.contains(" ")
                    && FileManager.default.fileExists(atPath: finding.path)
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

    private func location(of path: String) -> String {
        if path.hasPrefix("/") {
            return path
        }
        let base = root.hasPrefix("/") || directory == "." ? root : directory + "/" + root
        return base == "." ? path : base + "/" + path
    }

    private func isDirectory(_ path: String) -> Bool {
        let attributes = try? FileManager.default.attributesOfItem(atPath: location(of: path))
        return attributes?[.type] as? FileAttributeType == .typeDirectory
    }

    private func gitText(_ arguments: [String]) throws -> String {
        String(decoding: try git(arguments), as: UTF8.self)
    }

    private func git(_ arguments: [String]) throws -> Data {
        let process = Process()
        let output = Pipe()
        process.currentDirectoryURL = URL(fileURLWithPath: directory)
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments = ["git"] + arguments
        process.standardOutput = output
        try process.run()
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else {
            throw RepositoryError.gitFailed(arguments.first ?? "", process.terminationStatus)
        }
        return data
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
    /// A Git command, named by its subcommand, exited with this status.
    case gitFailed(String, Int32)

    package var description: String {
        switch self {
        case .gitFailed(let command, let status):
            "git \(command) failed with exit status \(status). Run the check from inside the repository."
        }
    }
}
