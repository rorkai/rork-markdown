import RorkMarkdown
import SwiftUI
import UIKit

/// One scroll view that places documents and SwiftUI views itself, some of them on a background.
///
/// The library does not offer the view to apps yet.
struct SectionList: UIViewControllerRepresentable {
    func makeUIViewController(context: Context) -> SectionListController {
        SectionListController()
    }

    func updateUIViewController(_ controller: SectionListController, context: Context) {}
}

/// Shows notes across the width with short formatted texts at the trailing side between them.
///
/// The last note streams in.
final class SectionListController: UIViewController {
    private let list = MarkdownScrollView(frame: .zero)
    private let last = MarkdownDocument(isComplete: false)
    private var stream: Task<Void, Never>?

    /// The look of the text on a background.
    private let tinted: MarkdownView.Configuration = {
        var configuration = MarkdownView.Configuration()
        configuration.textColor = .white
        let link = AttributeContainer().foregroundColor(.white).underlineStyle(.single)
        configuration.textAttributes[.link] = link
        configuration.listStyle = WhiteListStyle()
        return configuration
    }()

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        list.frame = view.bounds
        list.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        list.opensAtEnd = true
        list.configuration.codeHighlighter = DemoCodeHighlighter()
        view.addSubview(list)
        let notes = [
            SampleDocuments.gaugeAnswer, SampleDocuments.hikeAnswer, SampleDocuments.weekAnswer,
        ]
        let texts = [
            "Which gauge do I need for **4 mm** needles?",
            """
            Two things for the hike:

            1. What do I *pack*?
            2. When does the `last` bus leave?
            """,
            "And the week after?",
        ]
        var sections: [MarkdownScrollView.Section] = []
        for number in 0..<30 {
            let index = number % notes.count
            sections.append(short(texts[index], number: number, showsPicture: index == 1))
            sections.append(note(MarkdownDocument(notes[index]), number: number))
        }
        sections.append(short("One more, *slowly*.", number: 30, showsPicture: false))
        sections.append(note(last, number: 30))
        list.apply(sections)
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard stream == nil else {
            return
        }
        stream = Task { [last] in
            var rest = SampleDocuments.hikeAnswer[...]
            while !rest.isEmpty, !Task.isCancelled {
                last.append(String(rest.prefix(32)))
                rest = rest.dropFirst(32)
                try? await Task.sleep(for: .milliseconds(80))
            }
            last.finish()
        }
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        stream?.cancel()
    }

    /// Returns a section across the width.
    private func note(_ document: MarkdownDocument, number: Int) -> MarkdownScrollView.Section {
        var section = MarkdownScrollView.Section(
            id: "note \(number)",
            items: [.init(id: "note \(number)", document: document)]
        )
        section.margins = .init(top: 10, leading: 16, bottom: 10, trailing: 16)
        return section
    }

    /// Returns a section at the trailing side whose background is as wide as its longest line.
    private func short(
        _ text: String,
        number: Int,
        showsPicture: Bool
    ) -> MarkdownScrollView.Section {
        var items = [
            MarkdownScrollView.Item(
                id: "text \(number)",
                document: MarkdownDocument(text),
                configuration: tinted,
                margins: .init(top: 10, leading: 14, bottom: 10, trailing: 14)
            )
        ]
        if showsPicture {
            let picture = UIHostingConfiguration { Hills() }.margins(.all, 0)
            items.insert(
                .init(id: "picture \(number)", view: picture, estimatedHeight: 130),
                at: 0
            )
        }
        var section = MarkdownScrollView.Section(id: "text \(number)", items: items)
        section.margins = .init(top: 10, leading: 64, bottom: 10, trailing: 16)
        section.maximumWidth = 420
        section.alignment = .trailing
        section.hugsContent = true
        var background = UIBackgroundConfiguration.clear()
        background.backgroundColor = .systemIndigo
        background.cornerRadius = 18
        section.background = background
        return section
    }
}

/// Lists whose markers have the color of the text on a background.
private struct WhiteListStyle: MarkdownListStyle {
    func makeBody(configuration: Configuration) -> MarkdownList {
        configuration.content.markerForegroundStyle(.white)
    }
}

/// A picture that fills the top of a background.
private struct Hills: View {
    var body: some View {
        LinearGradient(colors: [.orange, .pink], startPoint: .top, endPoint: .bottom)
            .overlay(alignment: .bottom) {
                Image(systemName: "mountain.2.fill")
                    .resizable()
                    .scaledToFit()
                    .foregroundStyle(.indigo)
                    .padding(.horizontal, 40)
            }
            .frame(height: 130)
            .clipShape(.rect(topLeadingRadius: 18, topTrailingRadius: 18))
    }
}
