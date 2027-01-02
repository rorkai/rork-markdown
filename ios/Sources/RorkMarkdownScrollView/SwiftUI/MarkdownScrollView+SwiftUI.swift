public import RorkMarkdown
public import SwiftUI
public import UIKit

extension MarkdownScrollView.Section {
    /// Creates a section without margins and without a background.
    ///
    /// ```swift
    /// MarkdownScrollView.Section(id: note.id) {
    ///     MarkdownScrollView.Item(id: note.id, markdown: note.text)
    ///     if let photo = note.photo {
    ///         MarkdownScrollView.Item(id: "photo \(note.id)") { AsyncImage(url: photo) }
    ///     }
    /// }
    /// ```
    ///
    /// - Parameters:
    ///   - id: The id, which no other section of the view has.
    ///   - items: The items from top to bottom.
    public init(
        id: AnyHashable,
        @MarkdownScrollContentBuilder<MarkdownScrollView.Item>
        items: () -> [MarkdownScrollView.Item]
    ) {
        self.init(id: id, items: items())
    }

    /// Fills the area behind the items with a color.
    ///
    /// Set ``background`` for anything else, such as a border or a view of your app.
    ///
    /// - Parameters:
    ///   - color: The color.
    ///   - shape: A rectangle with the corners of the area.
    /// - Returns: The section with the background.
    public func background(_ color: Color, in shape: RoundedRectangle) -> Self {
        var configuration = UIBackgroundConfiguration.clear()
        configuration.backgroundColor = UIColor(color)
        configuration.cornerRadius = shape.cornerSize.height
        var section = self
        section.background = configuration
        return section
    }
}

extension MarkdownScrollView.Item {
    /// Creates an item that shows a text.
    ///
    /// Pass the whole text each time it grows, with `isComplete` set to `false` until it stops. The scroll
    /// view keeps a document for the text under the id of the item, and only reads what is new.
    ///
    /// - Parameters:
    ///   - id: The id of the item, which stays the same while its text changes.
    ///   - markdown: The whole text so far.
    ///   - isComplete: Whether the text is final. While it is `false`, the view can hold back the end of
    ///     the text, where later text may change what the syntax means.
    ///   - configuration: The look of the text, or `nil` for the one of the view.
    ///   - margins: The space around the text in points.
    public init(
        id: AnyHashable,
        markdown: String,
        isComplete: Bool = true,
        configuration: MarkdownView.Configuration? = nil,
        margins: NSDirectionalEdgeInsets = .zero
    ) {
        self.init(
            id: id,
            margins: margins,
            content: .text(markdown, isComplete: isComplete, configuration)
        )
    }

    /// Creates an item that shows a SwiftUI view.
    ///
    /// The view gets the width of its section and takes the height that it needs. A narrower one starts at
    /// the leading edge, as in a `List`. In a ``MarkdownScroll``, it has the environment of the scroll view.
    ///
    /// The scroll view makes the view within a screen of the visible part, and lets go of it once it is
    /// farther away. Its `@State` is lost then, so keep what has to last in your own data. While the
    /// height of the view changes, its content stays at the top.
    ///
    /// - Parameters:
    ///   - id: The id of the item.
    ///   - estimatedHeight: The height in points that the item has until its view is measured.
    ///   - text: The text that stands for the view when the reader copies a selection over it. A view
    ///     without a text stays out of the copy and never looks selected.
    ///   - margins: The space around the view in points.
    ///   - content: The view.
    public init(
        id: AnyHashable,
        estimatedHeight: CGFloat = 44,
        text: String? = nil,
        margins: NSDirectionalEdgeInsets = .zero,
        @ViewBuilder content: @escaping () -> some View
    ) {
        let configuration: ViewConfiguration = { number, environment in
            ItemContent(number: number, environment: environment, content: content).configuration
        }
        self.init(
            id: id,
            margins: margins,
            content: .view(configuration, estimatedHeight: estimatedHeight, text: text)
        )
    }
}

/// Makes the content of an item in a body of its own, so that SwiftUI follows what the content reads, such
/// as a model of the app.
///
/// The same hosting view shows the content of one item after another. Each begins with new state, because
/// its identity is the number of its item.
nonisolated private struct ItemContent<Content: View>: RemovableContent {
    let number: UInt64?
    let environment: EnvironmentValues?
    let content: (() -> Content)?

    static var none: Self {
        Self(number: nil, environment: nil, content: nil)
    }

    @MainActor var body: some View {
        if let content {
            let content = content()
                .id(number)
                .frame(
                    maxWidth: .infinity,
                    minHeight: 0,
                    maxHeight: .infinity,
                    alignment: .topLeading
                )
            if let environment {
                content.environment(\.self, environment)
            } else {
                content
            }
        }
    }
}

/// The content of a hosting view that can go away while the view stays.
protocol RemovableContent: View {
    /// A view that shows nothing.
    nonisolated static var none: Self { get }
}

extension RemovableContent {
    /// A configuration that shows the content in the space that it gets.
    nonisolated var configuration: UIHostingConfiguration<Self, EmptyView> {
        UIHostingConfiguration { self }
            .margins(.all, 0)
            .minSize(width: 0, height: 0)
    }
}

extension UIHostingConfiguration: ReusableConfiguration
where Content: RemovableContent, Background == EmptyView {
    var withoutContent: any UIContentConfiguration {
        Content.none.configuration
    }
}
