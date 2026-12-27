import RorkMarkdown
import SwiftUI

/// A reply that collects the pieces of text as they arrive.
@MainActor
@Observable
final class StreamingDocument {
    private(set) var text = ""
    private(set) var isComplete = false

    func receive(_ pieces: some AsyncSequence<String, any Error>) async throws {
        defer {
            isComplete = true
        }
        for try await piece in pieces {
            text += piece
        }
    }
}

struct StreamingDocumentView: View {
    let document: StreamingDocument

    var body: some View {
        ScrollView {
            Markdown(document.text, isComplete: document.isComplete)
                .padding()
        }
        .defaultScrollAnchor(.bottom, for: .initialOffset)
    }
}
