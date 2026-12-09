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
}
