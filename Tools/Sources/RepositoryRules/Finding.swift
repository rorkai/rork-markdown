/// A problem that a check found on one line.
package struct Finding: Error, Equatable, Sendable, CustomStringConvertible {
    /// The path of the file relative to the repository root, `title` or `body` for the text of a
    /// pull request, or a name with a space, such as `commit 1a2b3c4`, for a commit message.
    ///
    /// A file as an earlier commit left it is named the way Git names it, as in
    /// `1a2b3c4:Docs/Notes.md`.
    package var path: String

    /// The line of the problem, counted from 1.
    package var line: Int

    /// What is wrong and how to fix it, in sentences that a reader without context can act on.
    package var message: String

    package init(path: String, line: Int, message: String) {
        self.path = path
        self.line = line
        self.message = message
    }

    package var description: String {
        "\(path):\(line): \(message)"
    }
}
