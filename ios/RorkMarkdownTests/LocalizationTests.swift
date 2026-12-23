import Foundation
import Testing

@testable import RorkMarkdown

/// What VoiceOver reads for the copy button of a code block in the language of the test run.
let copyLabel = String(localized: "Copy", bundle: .module)

/// The words in the code are the English ones, so the catalog has no table for English.
@Test("Every language of the library has all of its words")
func languagesAreComplete() throws {
    let languages = Bundle.module.localizations.filter { $0 != "en" }
    let words = try languages.map { language in
        let table = try #require(
            Bundle.module.url(
                forResource: "Localizable",
                withExtension: "strings",
                subdirectory: nil,
                localization: language
            )
        )
        return try Set(#require(NSDictionary(contentsOf: table) as? [String: String]).keys)
    }
    let all = words.reduce(into: Set()) { $0.formUnion($1) }
    #expect(!all.isEmpty)
    for (language, words) in zip(languages, words) {
        #expect(words == all, "\(language) lacks \(all.subtracting(words).sorted())")
    }
}
