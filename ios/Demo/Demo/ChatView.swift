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
///
/// The menu of selected text can quote the text below the transcript and copy it as Markdown. A tap
/// on the box of a task checks it.
///
/// Three scenarios show a UIKit list in place of the transcript.
struct ChatView: View {
    @State var conversation: Conversation
    @State private var opensAtEnd = true

    /// The text that the reader quotes, as Markdown.
    @State private var quote: String?

    var body: some View {
        NavigationStack {
            content
                .onChange(of: conversation.scenario) {
                    opensAtEnd = true
                    quote = nil
                }
                .modifier(ScenarioStyle(scenario: conversation.scenario))
                .markdownEditMenu(menu)
                .safeAreaInset(edge: .bottom) {
                    if let quote {
                        QuoteRow(quote: quote) {
                            self.quote = nil
                        }
                    }
                }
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
                        if [.uikit, .sections, .rows].contains(conversation.scenario) {
                            EmptyView()
                        } else if conversation.isStreaming {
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

    @ViewBuilder
    private var content: some View {
        if conversation.scenario == .uikit {
            DocumentList()
                .ignoresSafeArea()
        } else if conversation.scenario == .sections {
            SectionList(menu: menu)
                .ignoresSafeArea()
        } else if conversation.scenario == .rows {
            RowList()
        } else {
            transcript
        }
    }

    private var transcript: some View {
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
                        .markdownTaskAction { task in
                            conversation.toggle(task, in: message)
                        }
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
        }
        .defaultScrollAnchor(opensAtEnd ? .bottom : nil, for: .initialOffset)
    }
}

extension ChatView {
    private func menu(
        for selection: MarkdownSelection,
        suggestedActions: [UIMenuElement]
    ) -> UIMenu {
        let quote = UIAction(title: "Quote") { _ in
            self.quote = selection.markdown
        }
        let copy = UIAction(title: "Copy as Markdown") { _ in
            UIPasteboard.general.string = selection.markdown
        }
        return UIMenu(children: [quote] + suggestedActions + [copy])
    }
}

/// The text that the reader quotes, with a button that removes it.
private struct QuoteRow: View {
    let quote: String
    let remove: () -> Void

    var body: some View {
        HStack(alignment: .top) {
            ScrollView {
                Markdown(quote)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .defaultScrollAnchor(.top)
            .scrollBounceBehavior(.basedOnSize)
            .frame(maxHeight: 160)
            .fixedSize(horizontal: false, vertical: true)
            Button("Remove quote", systemImage: "xmark", action: remove)
                .labelStyle(.iconOnly)
        }
        .padding(14)
        .background(.regularMaterial, in: .rect(cornerRadius: 18))
        .padding(.horizontal, 16)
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
