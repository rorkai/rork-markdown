public import RorkMarkdown
import SwiftUI
public import UIKit

extension MarkdownScrollView {
    /// Neighboring items with one place, one width and one background.
    ///
    /// A plain list is one section with everything in it. A text alone on its background is a section
    /// with one item. A picture, a text and a row of buttons on one background are a section with three.
    ///
    /// ```swift
    /// var section = MarkdownScrollView.Section(id: note.id, items: [
    ///     .init(id: note.id, document: note.document)
    /// ])
    /// section.margins = .init(top: 8, leading: 16, bottom: 8, trailing: 16)
    /// section.background = .listCell()
    /// ```
    public struct Section {
        /// The id, which no other section of the view has.
        public var id: AnyHashable

        /// The items from top to bottom.
        ///
        /// A section without items takes no space.
        public var items: [Item]

        /// The space in points around the background.
        ///
        /// A large margin on one side leaves a narrower column at the other side. It follows the view
        /// when it turns, so you don't apply other sections then. The default is no space.
        public var margins = NSDirectionalEdgeInsets.zero

        /// The largest width of the background in points, or `nil` for all the width between the
        /// margins.
        ///
        /// It keeps the lines short in a wide view, such as on an iPad. The default is `nil`.
        public var maximumWidth: CGFloat?

        /// The side where the section lies if it is narrower than the space between the margins.
        ///
        /// The default is ``MarkdownScrollView/HorizontalAlignment/leading``.
        public var alignment = HorizontalAlignment.leading

        /// Whether the background is only as wide as the widest line in the section.
        ///
        /// A code block, a table and a view of your app take the largest width. The background never gets
        /// narrower while a text grows. The default is `false`.
        public var hugsContent = false

        /// What lies behind the items, or `nil` for nothing.
        ///
        /// A `customView` of the configuration can draw anything, and touches go through it. The default
        /// is `nil`.
        public var background: UIBackgroundConfiguration?

        /// The color over selected text, or `nil` for the one that UIKit makes from the tint color of the
        /// view.
        ///
        /// Set it for a background of nearly that color, where nobody would see the selection. The color
        /// covers the text, so it needs transparency. The default is `nil`.
        public var selectionHighlightColor: UIColor?

        /// Creates a section without margins and without a background.
        ///
        /// - Parameters:
        ///   - id: The id, which no other section of the view has.
        ///   - items: The items from top to bottom.
        public init(id: AnyHashable, items: [Item]) {
            self.id = id
            self.items = items
        }
    }

    /// The side of the view where a section lies.
    public enum HorizontalAlignment {
        /// The side where a line of text starts in the layout direction of the view.
        case leading

        /// The middle between the margins.
        case center

        /// The side where a line of text ends in the layout direction of the view.
        case trailing
    }

    /// A document or a view of your app at one place in the scroll view.
    public struct Item {
        /// The content of an item.
        ///
        /// A configuration has many parts, so an item holds it by reference. Swift writes several
        /// functions that copy each part of a value.
        enum Content {
            /// Text for which the scroll view keeps a document.
            ///
            /// The items that the view has already hold that document in place of the text.
            indirect case text(String, isComplete: Bool, MarkdownView.Configuration?)

            /// A document of the app, or one that the scroll view keeps for a text.
            indirect case document(MarkdownDocument, MarkdownView.Configuration?, isOfText: Bool)
            case view(ViewConfiguration, estimatedHeight: CGFloat, text: String?)

            var document: MarkdownDocument? {
                if case .document(let document, _, _) = self { document } else { nil }
            }
        }

        /// Returns what makes the view of the item with a number in an environment of SwiftUI, or in the
        /// one of the system for `nil`.
        typealias ViewConfiguration =
            (_ number: UInt64, _ environment: EnvironmentValues?) -> any UIContentConfiguration

        /// The id, which no other item of the view has, also not in another section.
        public var id: AnyHashable

        /// The space in points between the item and its neighbors or the edges of the background.
        public var margins: NSDirectionalEdgeInsets
        var content: Content

        init(id: AnyHashable, margins: NSDirectionalEdgeInsets, content: Content) {
            self.id = id
            self.margins = margins
            self.content = content
        }

        /// Creates an item that shows a document.
        ///
        /// The view follows the document by itself. Append text to it or set another text, and call
        /// ``MarkdownScrollView/apply(_:animatingDifferences:anchor:)`` only if items come, go or move.
        ///
        /// - Parameters:
        ///   - id: The id of the item, which stays the same while the text of the document changes.
        ///   - document: The document, which only this item shows. If another scroll view gets it later,
        ///     the item stays empty at its height.
        ///   - configuration: The look of the document, or `nil` for
        ///     ``MarkdownScrollView/configuration``.
        ///   - margins: The space around the text in points.
        public init(
            id: AnyHashable,
            document: MarkdownDocument,
            configuration: MarkdownView.Configuration? = nil,
            margins: NSDirectionalEdgeInsets = .zero
        ) {
            self.id = id
            self.margins = margins
            content = .document(document, configuration, isOfText: false)
        }

        /// Creates an item that shows a view of your app.
        ///
        /// A `UIHostingConfiguration` shows a SwiftUI view.
        /// ``init(id:estimatedHeight:text:margins:content:)`` takes the view itself, and its items scroll
        /// with less work, because they share their hosting views.
        ///
        /// ```swift
        /// MarkdownScrollView.Item(id: "photo", view: UIHostingConfiguration { PhotoView(url) })
        /// ```
        ///
        /// The scroll view makes the view within a screen of the visible part, and uses it for other
        /// items once it is farther away. State that only the view knows, such as the `@State` of a
        /// SwiftUI view, is lost then, so keep it in your own data.
        ///
        /// - Parameters:
        ///   - id: The id of the item. An item that had this id before shows the new configuration in
        ///     the same view if it can.
        ///   - view: The configuration that makes the view.
        ///   - estimatedHeight: The height in points that the item has until its view is measured.
        ///   - text: The text that stands for the view when the reader copies a selection over it. A view
        ///     without a text stays out of the copy and never looks selected.
        ///   - margins: The space around the view in points.
        public init(
            id: AnyHashable,
            view: any UIContentConfiguration,
            estimatedHeight: CGFloat = 44,
            text: String? = nil,
            margins: NSDirectionalEdgeInsets = .zero
        ) {
            self.id = id
            self.margins = margins
            content = .view({ _, _ in view }, estimatedHeight: estimatedHeight, text: text)
        }
    }
}
