extension String {
    /// The text with every CRLF and every lone CR replaced by LF.
    ///
    /// Swift treats CRLF as a single `Character`, so splitting at LF alone never finds the line
    /// breaks of a CRLF text. Every reader normalizes before it splits.
    package var withUnixLineEndings: String {
        replacing("\r\n", with: "\n").replacing("\r", with: "\n")
    }

    /// The lines of the text, split at LF, CRLF or CR, without their line endings.
    package var lines: [String] {
        withUnixLineEndings.split(separator: "\n", omittingEmptySubsequences: false)
            .map(String.init)
    }
}
