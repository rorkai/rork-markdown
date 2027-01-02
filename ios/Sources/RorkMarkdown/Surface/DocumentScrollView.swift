package import UIKit

/// A scroll view that shows several documents and selects text across all of them.
///
/// A document that one of its items shows tells it about each change of the layout. Another such view
/// can take the document over. The ``MarkdownSurfaceView`` of a document leaves the touches on its text
/// to the scroll view.
@MainActor
package protocol DocumentScrollView: UIView, UITextInput {
    /// The interaction that selects text, or `nil` if the reader cannot select any.
    var textInteraction: UITextInteraction? { get }

    /// Leaves a document to another scroll view.
    func giveUp(_ document: MarkdownDocument)
}
