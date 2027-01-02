package import RorkMarkdown
package import UIKit

extension MarkdownScrollView {
    /// Neighboring items with one place, one width and one background.
    ///
    /// A text alone on its background is a section with one item. A picture, a text and a row of
    /// buttons on one background are a section with three. A plain list is one section with
    /// everything in it.
    package struct Section {
        /// The id, which no other section of the view has.
        package var id: AnyHashable

        /// The items from top to bottom.
        package var items: [Item]

        /// The space around the background.
        ///
        /// A large margin on the side away from the section limits its width. That limit follows the
        /// view when it turns, so an app does not apply other sections then.
        package var margins = NSDirectionalEdgeInsets.zero

        /// The largest width of the background, or `nil` for all the width between the margins.
        ///
        /// It keeps the lines short in a wide view, where the margins leave too much.
        package var maximumWidth: CGFloat?

        /// The side of the view where the section lies when it is narrower than the space between
        /// the margins.
        package var alignment = HorizontalAlignment.leading

        /// Whether the background is only as wide as the widest line in the section.
        ///
        /// A code block, a table and a view of the app take the largest width. The background keeps
        /// its width when a text gets another line, although the word that moved there made the
        /// longest line shorter.
        package var hugsContent = false

        /// What lies behind the items, or `nil` for nothing.
        ///
        /// A `customView` of the configuration can draw anything. Touches go through it.
        package var background: UIBackgroundConfiguration?

        /// The color of the highlight of selected text, or `nil` for the one that UIKit makes from the
        /// tint color of the view.
        ///
        /// Nobody sees the highlight on a background of nearly its color. The color covers the text,
        /// so it needs transparency.
        package var selectionHighlightColor: UIColor?

        package init(id: AnyHashable, items: [Item]) {
            self.id = id
            self.items = items
        }
    }

    /// The side of the view where a section lies.
    package enum HorizontalAlignment {
        case leading, center, trailing
    }

    /// What the view shows at one place.
    package struct Item {
        /// The content of an item.
        ///
        /// A configuration has many parts, so an item holds it by reference. Swift writes several
        /// functions that copy each part of a value.
        enum Content {
            indirect case document(MarkdownDocument, configuration: MarkdownView.Configuration?)
            case view(any UIContentConfiguration, estimatedHeight: CGFloat, text: String?)

            var document: MarkdownDocument? {
                if case .document(let document, _) = self { document } else { nil }
            }
        }

        /// The id, which no other item of the view has.
        package var id: AnyHashable

        /// The space between the item and the items above and below it or the edges of the
        /// background.
        package var margins: NSDirectionalEdgeInsets
        let content: Content

        /// Creates an item that shows a document.
        ///
        /// - Parameters:
        ///   - id: The id of the item.
        ///   - document: The document, which only this item shows.
        ///   - configuration: The look of the document, or `nil` for the one of the scroll view.
        ///   - margins: The space around the text.
        package init(
            id: AnyHashable,
            document: MarkdownDocument,
            configuration: MarkdownView.Configuration? = nil,
            margins: NSDirectionalEdgeInsets = .zero
        ) {
            self.id = id
            self.margins = margins
            content = .document(document, configuration: configuration)
        }

        /// Creates an item that shows a view of the app.
        ///
        /// - Parameters:
        ///   - id: The id of the item, under which the view shows a new configuration in place.
        ///   - view: The configuration that makes the view, for example a `UIHostingConfiguration`.
        ///   - estimatedHeight: The height that the item has until the view measured itself.
        ///   - text: The text that stands for the view in a copy, or `nil` to leave the view out. A
        ///     selection that goes over the view shows it as selected only with a text.
        ///   - margins: The space around the view.
        package init(
            id: AnyHashable,
            view: any UIContentConfiguration,
            estimatedHeight: CGFloat,
            text: String? = nil,
            margins: NSDirectionalEdgeInsets = .zero
        ) {
            self.id = id
            self.margins = margins
            content = .view(view, estimatedHeight: estimatedHeight, text: text)
        }
    }
}
