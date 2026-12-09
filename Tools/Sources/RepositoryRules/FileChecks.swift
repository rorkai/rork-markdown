extension Repository {
    /// The pathspecs of the Markdown files that the prose check reads by default.
    ///
    /// Files under a `Fixtures` directory are input for tests, not prose, so they are left out.
    package static let markdownPathspecs = ["*.md", ":(exclude,glob)**/Fixtures/**"]

    /// Returns the prose problems in Markdown files, and a finding for each file that cannot be
    /// read as UTF-8 text.
    package func markdownFindings(in paths: [String]) -> [Finding] {
        paths.flatMap { path -> [Finding] in
            switch text(of: path) {
            case .success(let text):
                let document = MarkdownText.document(parsing: text, allowsFrontMatter: true)
                return Prose.findings(
                    in: MarkdownText.proseBlocks(in: document),
                    kind: path == "README.md" ? .readme : .markdown,
                    path: path
                )
            case .failure(let finding):
                return [finding]
            }
        }
    }

    /// The extensions of binary assets, whose contents the public-text check cannot read.
    package static let binaryAssetExtensions: Set<String> = [
        "a", "aiff", "bmp", "car", "dylib", "gif", "gz", "heic", "heif", "icns", "ico", "jpeg",
        "jpg", "m4a", "m4v", "mov", "mp3", "mp4", "otf", "pdf", "png", "tar", "tiff", "ttc", "ttf",
        "wav", "webp", "woff", "woff2", "zip",
    ]

    /// Returns the public-text problems in files and their paths.
    ///
    /// The contents of a binary asset, named by its extension, are skipped, and its path is still
    /// checked. Any other file that is not UTF-8 text is a problem, because the check cannot read
    /// it. So is a path that names no readable file.
    package func publicFindings(in paths: [String]) -> [Finding] {
        paths.flatMap { Self.publicFindings(path: $0, contents: contents(of: $0)) }
    }

    /// Returns the public-text problems in each file that the selected commits add or change, as
    /// each commit left it, and in its path.
    ///
    /// A push publishes every commit, not only the last one. A private detail that one commit adds
    /// and a later commit removes is still published, so the check reads each commit. Each finding
    /// names the file the way Git does, as in `1a2b3c4:Docs/Notes.md`.
    ///
    /// - Parameter revisions: Revisions that `git log` accepts, as in ``commits(in:)``.
    /// - Returns: The problems, oldest commit first.
    /// - Throws: ``RepositoryError/gitFailed(_:_:)`` when Git cannot read the revisions.
    package func publicFindings(inCommits revisions: [String]) throws -> [Finding] {
        try changedFiles(in: revisions).flatMap { file in
            Self.publicFindings(path: file.path, contents: file.contents).map {
                Finding(path: "\(file.commit):\($0.path)", line: $0.line, message: $0.message)
            }
        }
    }

    private static func publicFindings(
        path: String,
        contents: @autoclosure () -> Contents
    ) -> [Finding] {
        var findings = PublicText.problems(in: path).map {
            Finding(path: path, line: 1, message: "The path of this file breaks a rule. \($0)")
        }
        guard !PublicText.exemptPaths.contains(path) else {
            return findings
        }
        switch contents() {
        case .text(let text):
            for (index, line) in text.lines.enumerated() {
                findings += PublicText.problems(in: line).map {
                    Finding(path: path, line: index + 1, message: $0)
                }
            }
        case .binary where isBinaryAsset(path):
            break
        case .binary:
            findings.append(
                Finding(
                    path: path,
                    line: 1,
                    message:
                        "The file is not UTF-8 text, so the public-text check cannot read it. "
                        + "Save it as UTF-8, or use a binary asset format."
                )
            )
        case .missing:
            findings.append(
                Finding(path: path, line: 1, message: "The file does not exist or cannot be read.")
            )
        }
        return findings
    }

    private static func isBinaryAsset(_ path: String) -> Bool {
        let name = path.split(separator: "/").last ?? ""
        guard let dot = name.lastIndex(of: "."), dot != name.startIndex else {
            return false
        }
        return binaryAssetExtensions.contains(name[name.index(after: dot)...].lowercased())
    }
}
