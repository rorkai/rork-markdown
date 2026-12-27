import Foundation
import Observation
import RorkMarkdown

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

    /// The messages older than the first one in ``messages``, oldest first.
    ///
    /// The transcript shows them only after the reader asks for them.
    private(set) var earlierMessages: [Message] = []
    private(set) var scenario: DemoScenario
    private var nextID = 0
    private var stream: Task<Void, Never>?

    /// The characters that one streamed update adds, and the time between updates.
    ///
    /// Language models stream about 300 to 530 characters per second in updates about 80 ms
    /// apart, so the demo streams 32 characters every 80 ms.
    private let charactersPerUpdate = 32
    private let updateInterval = Duration.milliseconds(80)

    /// The number of messages that the history scenario shows first and adds on each request.
    private let batchSize = 20

    init(scenario: DemoScenario) {
        self.scenario = scenario
        show(scenario)
    }

    var isStreaming: Bool {
        stream != nil
    }

    var hasEarlierMessages: Bool {
        !earlierMessages.isEmpty
    }

    func show(_ scenario: DemoScenario) {
        stopStreaming()
        self.scenario = scenario
        messages = []
        earlierMessages = []
        switch scenario {
        case .chat:
            add(.reader, SampleReplies.gaugeQuestion)
            add(.assistant, SampleReplies.gaugeAnswer)
        case .styled:
            add(.reader, SampleReplies.gaugeQuestion)
            add(.assistant, SampleReplies.gaugeAnswer)
            add(.reader, SampleReplies.gaugeChoiceQuestion)
            add(.assistant, SampleReplies.gaugeChoiceAnswer)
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
        case .history:
            let exchanges = [
                (SampleReplies.gaugeQuestion, SampleReplies.gaugeAnswer),
                (SampleReplies.hikeQuestion, SampleReplies.hikeAnswer),
                (SampleReplies.summaryQuestion, SampleReplies.summaryAnswer),
            ]
            for number in 1...60 {
                let (question, answer) = exchanges[(number - 1) % exchanges.count]
                add(.reader, "\(number). \(question)")
                add(.assistant, answer)
            }
            earlierMessages = Array(messages.dropLast(batchSize))
            messages.removeFirst(earlierMessages.count)
        case .code:
            add(.reader, SampleReplies.codeQuestion)
            streamReply(SampleReplies.codeAnswer)
        case .blocks:
            add(.reader, SampleReplies.weekQuestion)
            streamReply(SampleReplies.weekAnswer)
        case .tables:
            add(.reader, SampleReplies.gaugeChoiceQuestion)
            streamReply(SampleReplies.gaugeChoiceAnswer)
        case .math:
            add(.reader, SampleReplies.readingsQuestion)
            streamReply(SampleReplies.readingsAnswer)
        case .images:
            add(.reader, SampleReplies.trailQuestion)
            streamReply(SampleReplies.trailAnswer)
        case .readme:
            add(.reader, SampleReplies.pendulumQuestion)
            streamReply(SampleReplies.pendulumAnswer)
        }
    }

    /// Moves the latest batch of earlier messages to the start of the transcript, the way an app
    /// shows a page of history that it loads from storage.
    func showEarlierMessages() {
        let batch = earlierMessages.suffix(batchSize)
        earlierMessages.removeLast(batch.count)
        messages.insert(contentsOf: batch, at: 0)
    }

    /// Checks or unchecks a task that the reader tapped in a reply.
    func toggle(_ task: MarkdownTask, in message: Message) {
        guard let index = messages.firstIndex(where: { $0.id == message.id }) else {
            return
        }
        task.toggle(in: &messages[index].text)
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

    /// Streams a reply into the transcript.
    ///
    /// Each update adds to the text of the message, so that the tasks that the reader checked in the
    /// meantime stay checked.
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
                let start = end
                end =
                    reply.index(start, offsetBy: charactersPerUpdate, limitedBy: reply.endIndex)
                    ?? reply.endIndex
                messages[index].text += reply[start..<end]
            }
            self?.stopStreaming()
        }
    }
}
