/// The comment rule for YAML, shell scripts and Makefiles, whose comments start with `#`.
///
/// A `#` starts a comment when it begins the line or follows whitespace outside quotes. These
/// comments stay allowed: a shebang on the first line, a version after a pinned action SHA such as
/// `# v7.0.1`, and directives for ShellCheck and the YAML language server.
package enum ScriptComments {
    /// The message for a comment that is not allowed.
    package static let message =
        "Delete this comment. Say it in a step name, a variable name or the commit message."

    /// Returns the line numbers, counted from 1, of comments that are not allowed.
    package static func disallowedCommentLines(in text: String) -> [Int] {
        var lines: [Int] = []
        let allLines = text.split(separator: "\n", omittingEmptySubsequences: false)
        for (index, line) in allLines.enumerated() {
            guard let comment = comment(in: line), !isAllowed(comment, onFirstLine: index == 0)
            else {
                continue
            }
            lines.append(index + 1)
        }
        return lines
    }

    private static func isAllowed(_ comment: Substring, onFirstLine: Bool) -> Bool {
        (onFirstLine && comment.hasPrefix("#!"))
            || comment.wholeMatch(of: /# v\d+(?:\.\d+)*/) != nil
            || comment.hasPrefix("# shellcheck ")
            || comment.hasPrefix("# yaml-language-server:")
    }

    private static func comment(in line: Substring) -> Substring? {
        var quote: Character?
        var previous: Character = " "
        for index in line.indices {
            let character = line[index]
            if let open = quote {
                if character == open {
                    quote = nil
                }
            } else if character == "\"" || character == "'" {
                quote = character
            } else if character == "#", previous == " " || previous == "\t" {
                return line[index...]
            }
            previous = character
        }
        return nil
    }
}
