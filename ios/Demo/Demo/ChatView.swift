import RorkMarkdown
import SwiftUI

/// A chat transcript whose replies are Markdown views.
///
/// The Markdown views keep the transcript at its end while the reader is there, so a streamed
/// reply stays in view. Once the reader scrolls up, the text they read stays where it is while
/// the reply grows below it.
///
/// If the conversation has earlier messages, a button above the first message shows the next
/// batch. The scroll view keeps its offset, so the reader then sees the start of that batch. The
/// button turns off the bottom anchor first, because iOS 26 applies the initial anchor again
/// until the reader drags the scroll view.
struct ChatView: View {
    @State var conversation: Conversation
    @State private var opensAtEnd = true

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    if conversation.hasEarlierMessages {
                        Button("Show earlier messages") {
                            opensAtEnd = false
                            conversation.showEarlierMessages()
                        }
                        .frame(maxWidth: .infinity)
                    }
                    ForEach(conversation.messages) { message in
                        MessageRow(message: message)
                    }
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
            }
            .defaultScrollAnchor(opensAtEnd ? .bottom : nil, for: .initialOffset)
            .onChange(of: conversation.scenario) {
                opensAtEnd = true
            }
            .modifier(ScenarioStyle(scenario: conversation.scenario))
            .navigationTitle(conversation.scenario.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu("Scenarios", systemImage: "list.bullet") {
                        ForEach(DemoScenario.allCases) { scenario in
                            Button(scenario.title) {
                                conversation.show(scenario)
                            }
                        }
                    }
                }
                ToolbarItem(placement: .bottomBar) {
                    if conversation.isStreaming {
                        Button("Stop", systemImage: "stop.fill") {
                            conversation.stopStreaming()
                        }
                    } else {
                        Button("Ask about a hike", systemImage: "paperplane") {
                            conversation.askForHike()
                        }
                    }
                }
            }
        }
    }
}

/// A message, with the reader's on the trailing side in a bubble and replies across the width.
struct MessageRow: View {
    let message: Message

    var body: some View {
        switch message.author {
        case .reader:
            Text(message.text)
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
                .background(.fill.tertiary, in: .rect(cornerRadius: 18))
                .frame(maxWidth: .infinity, alignment: .trailing)
                .padding(.leading, 48)
        case .assistant:
            Markdown(message.text, isComplete: !message.isWriting)
        }
    }
}
