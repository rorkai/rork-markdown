import RorkMarkdown
import SwiftUI

/// A reply that collects the pieces of text as they arrive.
@MainActor
@Observable
final class StreamingReply {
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

struct StreamingReplyView: View {
    let pieces: AsyncThrowingStream<String, any Error>
    @State private var reply = StreamingReply()

    var body: some View {
        ScrollView {
            Markdown(reply.text, isComplete: reply.isComplete)
                .padding()
        }
        .defaultScrollAnchor(.bottom, for: .initialOffset)
        .task {
            try? await reply.receive(pieces)
        }
    }
}
