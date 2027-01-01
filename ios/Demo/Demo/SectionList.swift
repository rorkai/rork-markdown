import RorkMarkdown
import RorkMarkdownScrollView
import SwiftUI
import UIKit

/// One scroll view that places documents and SwiftUI views itself, some of them on a background.
///
/// The library does not offer the view to apps yet. The launch arguments `-AppleTextDirection YES`
/// and `-NSForceRightToLeftWritingDirection YES` show it from right to left with texts in Arabic.
struct SectionList: UIViewControllerRepresentable {
    /// Returns the menu for selected text.
    let menu: (_ selection: MarkdownSelection, _ suggestedActions: [UIMenuElement]) -> UIMenu?

    func makeUIViewController(context: Context) -> SectionListController {
        SectionListController()
    }

    func updateUIViewController(_ controller: SectionListController, context: Context) {
        controller.list.editMenuProvider = { menu($1, $3) }
    }
}

/// Shows notes across the width with short formatted texts at the trailing side between them.
///
/// One of the short texts shares its background with a picture and two buttons. The last note
/// streams in below rows that open under a tap.
final class SectionListController: UIViewController {
    let list = MarkdownScrollView(frame: .zero)
    private let last = MarkdownDocument(isComplete: false)
    private let texts =
        UIApplication.shared.userInterfaceLayoutDirection == .rightToLeft
        ? SectionTexts.arabic : .english
    private var sections: [MarkdownScrollView.Section] = []

    /// The notes by the ids of their items.
    private var notes: [AnyHashable: MarkdownDocument] = [:]
    private lazy var steps = SectionSteps(texts: texts)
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
        list.isSelectable = true
        list.configuration.codeHighlighter = DemoCodeHighlighter()
        list.taskHandler = { [weak self] _, task, item in
            if let note = self?.notes[item] {
                task.toggle(in: &note.text)
            }
        }
        view.addSubview(list)
        for number in 0..<30 {
            let index = number % texts.notes.count
            sections.append(short(texts.questions[index], number: number, showsMore: index == 1))
            sections.append(note(MarkdownDocument(texts.notes[index]), number: number))
        }
        sections.append(short(texts.lastQuestion, number: 30, showsMore: false))
        steps.onChange = { [weak self] in self?.show(anchor: $0) }
        show()
    }

    /// Shows the steps as they are now, between the texts that stay the same and the last note.
    ///
    /// - Parameter anchor: The id of the title that a person tapped, or `nil` if the demo itself
    ///   opens or closes a step.
    private func show(anchor: AnyHashable? = nil) {
        list.apply(
            sections + steps.sections + [note(last, number: 30)],
            animatingDifferences: true,
            anchor: anchor
        )
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard stream == nil else {
            return
        }
        stream = Task { [last, texts, steps] in
            try? await Task.sleep(for: .seconds(1))
            async let run: Void = steps.run()
            try? await Task.sleep(for: .seconds(2))
            var rest = texts.notes[1][...]
            while !rest.isEmpty, !Task.isCancelled {
                last.append(String(rest.prefix(16)))
                rest = rest.dropFirst(16)
                try? await Task.sleep(for: .milliseconds(80))
            }
            last.finish()
            await run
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
        notes[section.items[0].id] = document
        section.margins = .init(top: 10, leading: 16, bottom: 10, trailing: 16)
        return section
    }

    /// Returns a section at the trailing side whose background is as wide as its longest line, or
    /// as wide as it can be with a picture above the text and buttons below it.
    private func short(
        _ text: String,
        number: Int,
        showsMore: Bool
    ) -> MarkdownScrollView.Section {
        var items = [
            MarkdownScrollView.Item(
                id: "text \(number)",
                document: MarkdownDocument(text),
                configuration: tinted,
                margins: .init(top: 10, leading: 14, bottom: 10, trailing: 14)
            )
        ]
        if showsMore {
            let picture = UIHostingConfiguration { Hills() }.margins(.all, 0)
            items.insert(
                .init(id: "picture \(number)", view: picture, estimatedHeight: 130),
                at: 0
            )
            let actions = UIHostingConfiguration { Actions(titles: texts.actions) }
                .margins(.all, 0)
            items.append(
                .init(
                    id: "actions \(number)",
                    view: actions,
                    estimatedHeight: 32,
                    margins: .init(top: 0, leading: 14, bottom: 12, trailing: 14)
                )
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
        section.selectionHighlightColor = .white.withAlphaComponent(0.35)
        return section
    }
}

/// The texts of the list in one language.
struct SectionTexts {
    let questions: [String]
    let notes: [String]
    let lastQuestion: String
    let actions: [String]

    /// The titles of the steps before the last note.
    let steps: [String]

    /// The body of the first step.
    let guide: String

    /// The title of the button that shows the rain in the body of the second step.
    let rain: String

    /// What VoiceOver says for a step with its body and for one without it.
    let stepStates: (open: String, closed: String)

    static let english = SectionTexts(
        questions: [
            "Is the **ridge trail** open on Sunday?",
            """
            Two things for the hike:

            1. What do I *pack*?
            2. When does the `last` bus leave?
            """,
            "And the week after?",
        ],
        notes: [
            """
            Yes, **all year**. Snow can close the upper part in January.

            - The north car park opens at 7:00.
            - Dogs stay on a lead near the lake.
            """,
            SampleDocuments.hikeAnswer,
            SampleDocuments.weekAnswer,
        ],
        lastQuestion: "One more, *slowly*.",
        actions: ["Show map", "Share"],
        steps: [
            "Read the trail guide", "Compare the forecast", "Look up the last bus",
            "Load the map",
        ],
        guide: """
            The guide has **three routes** to the lake:

            1. Through the forest, 9 km and flat.
            2. Along the river, 11 km with two bridges.
            3. Over the ridge, 14 km with 600 m of climbing.

            The third one has the best view and *no shade*.
            """,
        rain: "Chance of rain",
        stepStates: ("Expanded", "Collapsed")
    )

    static let arabic = SectionTexts(
        questions: [
            "هل المسار **مفتوح** يوم الأحد؟",
            """
            شيئان عن النزهة:

            1. ماذا **أحمل** معي؟
            2. متى تغادر آخر حافلة؟
            """,
            "والأسبوع الذي يليه؟",
        ],
        notes: [
            """
            نعم، **طوال العام**. قد يغلق الثلج الجزء العلوي في يناير.

            - يفتح موقف السيارات الساعة 7:00.
            - تبقى الكلاب مقيدة قرب البحيرة.
            """,
            SampleDocuments.arabicAnswer,
            SampleDocuments.arabicAnswer,
        ],
        lastQuestion: "مرة أخرى، **ببطء**.",
        actions: ["عرض الخريطة", "مشاركة"],
        steps: [
            "قراءة دليل المسار", "مقارنة توقعات الطقس", "البحث عن آخر حافلة", "تحميل الخريطة",
        ],
        guide: """
            في الدليل **ثلاثة مسارات** إلى البحيرة:

            1. عبر الغابة، 9 كم من دون صعود.
            2. بمحاذاة النهر، 11 كم مع جسرين.
            3. فوق الجبل، 14 كم مع صعود 600 م.
            """,
        rain: "احتمال المطر",
        stepStates: ("مفتوح", "مغلق")
    )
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

/// Two buttons below the text on a background.
private struct Actions: View {
    let titles: [String]

    var body: some View {
        HStack(spacing: 8) {
            ForEach(titles, id: \.self) { title in
                Button(title) {}
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.white)
                    .frame(maxWidth: .infinity, minHeight: 32)
                    .background(.white.opacity(0.2), in: .capsule)
            }
        }
    }
}
