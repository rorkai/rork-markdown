import Foundation
import Observation

/// One message of the conversation.
struct Message: Identifiable {
    enum Author {
        case reader
        case assistant
    }

    let id: Int
    let author: Author
    var text: String
    var isWriting = false
}

/// The messages that the demo shows, and the reply that streams into it.
@MainActor
@Observable
final class Conversation {
    private(set) var messages: [Message] = []
    private(set) var scenario: DemoScenario
    private var nextID = 0
    private var stream: Task<Void, Never>?

    /// The characters that one streamed update adds, and the time between updates.
    ///
    /// Language models stream about 300 to 530 characters per second in updates about 80 ms
    /// apart, so the demo streams 32 characters every 80 ms.
    private let charactersPerUpdate = 32
    private let updateInterval = Duration.milliseconds(80)

    init(scenario: DemoScenario) {
        self.scenario = scenario
        show(scenario)
    }

    var isStreaming: Bool {
        stream != nil
    }

    func show(_ scenario: DemoScenario) {
        stopStreaming()
        self.scenario = scenario
        messages = []
        switch scenario {
        case .chat, .styled:
            add(.reader, SampleReplies.gaugeQuestion)
            add(.assistant, SampleReplies.gaugeAnswer)
        case .streaming:
            add(.reader, SampleReplies.gaugeQuestion)
            add(.assistant, SampleReplies.gaugeAnswer)
            add(.reader, SampleReplies.hikeQuestion)
            streamReply(SampleReplies.hikeAnswer)
        case .long:
            add(.reader, SampleReplies.manualQuestion)
            add(.assistant, SampleReplies.longManual)
            add(.reader, SampleReplies.summaryQuestion)
            add(.assistant, SampleReplies.summaryAnswer)
        case .rightToLeft:
            add(.reader, SampleReplies.arabicQuestion)
            add(.assistant, SampleReplies.arabicAnswer)
        }
    }

    func askForHike() {
        add(.reader, SampleReplies.hikeQuestion)
        streamReply(SampleReplies.hikeAnswer)
    }

    func stopStreaming() {
        stream?.cancel()
        stream = nil
        if let index = messages.indices.last, messages[index].isWriting {
            messages[index].isWriting = false
        }
    }

    private func add(_ author: Message.Author, _ text: String, isWriting: Bool = false) {
        messages.append(Message(id: nextID, author: author, text: text, isWriting: isWriting))
        nextID += 1
    }

    private func streamReply(_ reply: String) {
        stopStreaming()
        add(.assistant, "", isWriting: true)
        let index = messages.count - 1
        let clock = ContinuousClock()
        stream = Task { [weak self, charactersPerUpdate, updateInterval] in
            var end = reply.startIndex
            var deadline = clock.now
            while end < reply.endIndex {
                deadline += updateInterval
                try? await clock.sleep(until: deadline)
                guard let self, !Task.isCancelled else {
                    return
                }
                end =
                    reply.index(end, offsetBy: charactersPerUpdate, limitedBy: reply.endIndex)
                    ?? reply.endIndex
                messages[index].text = String(reply[..<end])
            }
            self?.stopStreaming()
        }
    }
}
