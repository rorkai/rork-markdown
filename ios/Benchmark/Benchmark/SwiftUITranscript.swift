import Observation
import RorkMarkdown
import SwiftUI

/// One message of the SwiftUI conversation, which streams its Markdown source as text.
@MainActor
@Observable
final class TextMessage: Identifiable {
    let id: Int
    private(set) var text: String
    @ObservationIgnored private let source: [UInt16]
    @ObservationIgnored private var length: Int

    /// Creates a message that shows a document's source up to an offset, and streams the rest.
    ///
    /// - Parameters:
    ///   - id: The message's position in the conversation.
    ///   - document: The document whose Markdown source the message shows.
    ///   - offset: The UTF-16 offset up to which the message shows the source at first, or `nil`
    ///     for a finished message.
    init(id: Int, document: TestDocument, streamingFrom offset: Int? = nil) {
        self.id = id
        source = document.source
        length = Self.boundary(in: document.source, near: offset ?? document.source.count)
        text = String(decoding: document.source[..<length], as: UTF16.self)
    }

    /// Creates a finished message that shows Markdown source.
    ///
    /// - Parameters:
    ///   - id: The message's position in the conversation.
    ///   - text: The Markdown source of the message.
    init(id: Int, text: String) {
        self.id = id
        source = Array(text.utf16)
        length = source.count
        self.text = text
    }

    /// Whether the message shows all of its source.
    var isComplete: Bool {
        length == source.count
    }

    /// Adds the next part of the source to the text, the way an app adds a streamed chunk.
    func streamNextUpdate() {
        let end = Self.boundary(in: source, near: length + Scenario.unitsPerUpdate)
        text += String(decoding: source[length..<end], as: UTF16.self)
        length = end
    }

    private static func boundary(in source: [UInt16], near offset: Int) -> Int {
        let end = min(offset, source.count)
        return end < source.count && UTF16.isTrailSurrogate(source[end]) ? end + 1 : end
    }
}

/// A SwiftUI scroll view of Markdown views, the way a SwiftUI chat shows a conversation.
///
/// The view does not scroll on its own. Each Markdown view keeps the end of the scroll view in
/// view while its reply grows, because the scroll view shows its end when the run starts.
struct SwiftUITranscript: View {
    let messages: [TextMessage]

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                ForEach(messages) { message in
                    Markdown(message.text, isComplete: message.isComplete)
                }
            }
            .padding(16)
        }
        .defaultScrollAnchor(.bottom, for: .initialOffset)
    }
}
