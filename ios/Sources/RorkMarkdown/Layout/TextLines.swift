extension String {
    /// The parts of the text between its line endings, each of which is a CRLF, an LF or a lone CR.
    ///
    /// A line ending at the very end starts no new line.
    var lines: [String] {
        var lines: [String] = []
        var line = UnicodeScalarView()
        var afterCarriageReturn = false
        var endsWithBreak = false
        for scalar in unicodeScalars {
            if scalar == "\n", afterCarriageReturn {
                afterCarriageReturn = false
                continue
            }
            afterCarriageReturn = scalar == "\r"
            endsWithBreak = scalar == "\n" || scalar == "\r"
            if endsWithBreak {
                lines.append(String(line))
                line = UnicodeScalarView()
            } else {
                line.append(scalar)
            }
        }
        if !line.isEmpty || !endsWithBreak {
            lines.append(String(line))
        }
        return lines
    }
}
