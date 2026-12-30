import CRorkMarkdown

/// The names that people know languages by, for the words that code blocks give after their fence.
///
/// Only the row above the code and VoiceOver use the names. Highlighters and renderers get the word
/// itself.
package enum CodeLanguageName {
    /// Returns the name to show for the language of a code block.
    ///
    /// The case of the word does not matter, so `Swift` and `swift` both show as "Swift".
    ///
    /// - Parameter word: The word that the info string of the block starts with.
    /// - Returns: The name of the language, or `word` itself if the core knows no name for it.
    package static func name(for word: String) -> String {
        var word = word
        var name: UnsafePointer<UInt8>?
        var length = 0
        _ = word.withUTF8 { rmd_code_language_name($0.baseAddress, $0.count, &name, &length) }
        guard let name else {
            return word
        }
        return String(decoding: UnsafeBufferPointer(start: name, count: length), as: UTF8.self)
    }
}
