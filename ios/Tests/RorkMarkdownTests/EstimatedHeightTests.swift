import Testing
import UIKit

@testable import RorkMarkdown

/// The height that text takes before it is laid out, in the scripts whose fonts and lines differ.
@MainActor
struct EstimatedHeightTests {
    /// Text on a phone, some of it in a second text size too.
    nonisolated static let samples: [(language: String, size: UIContentSizeCategory)] =
        ["ar", "en", "hi", "ja", "ko", "my", "ru", "th", "zh"].map { ($0, .large) }
        + ["ko", "my"].map { ($0, .extraExtraExtraLarge) }

    @Test(arguments: samples)
    func textThatWaitsHasAboutTheHeightOfItsLayout(
        language: String,
        size: UIContentSizeCategory
    ) async throws {
        let paragraphs = try #require(try HumanRights.paragraphs()[language])
        let style = LayoutStyle.standard(for: .traits(.light, size))
        let first = makePendingLayout(document(paragraphs.prefix(1)), style: style)
        await first.waitForLayout()
        let start = first.height + CGFloat(paragraphs.count - 1) * style.blockSpacing

        let jobs = HeldJobs()
        let layout = makePendingLayout(document(paragraphs), style: style, jobs: jobs)
        layout.visibleHeight = 1
        jobs.startNext()
        await jobs.held()
        let estimate = layout.height - start
        jobs.isHolding = false
        jobs.startNext()
        await layout.waitForLayout()
        let height = layout.height - start
        #expect(abs(estimate / height - 1) < 0.12, "\(estimate) for \(height)")
    }

    private func document(_ paragraphs: some Sequence<String>) -> TestDocument {
        TestDocument(paragraphs.map { .paragraph([.text($0)]) })
    }
}

/// The first two articles of the Universal Declaration of Human Rights in each language of the test.
private enum HumanRights {
    static func paragraphs() throws -> [String: [String]] {
        let file = LayoutSamples.directory.appending(path: "HumanRights.json")
        return try JSONDecoder().decode([String: [String]].self, from: Data(contentsOf: file))
    }
}
