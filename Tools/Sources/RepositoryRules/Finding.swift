/// A problem that a check found on one line.
package struct Finding: Equatable, Sendable, CustomStringConvertible {
    /// The path of the file relative to the repository root, or `title` or `body` for the text
    /// of a pull request.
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
