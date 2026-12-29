package import UIKit

/// Shows a document that other views can have too.
///
/// A document has one width and one look, so only one view shows it. Two views of different widths
/// would otherwise lay it out again in turn without an end.
extension MarkdownSurfaceView {
    /// Lets go of the earlier document, and shows the new one if this view is in a window.
    func documentDidSwitch(from earlierDocument: MarkdownDocument?) {
        guard document !== earlierDocument else {
            return
        }
        earlierDocument?.remove(self)
        isAppearanceApplied = false
        sizeWithoutDocument = nil
        if document == nil {
            layout = nil
        }
        takeDocument()
    }

    /// Shows the document in this view instead of the one that shows it, if this view is in a window.
    package func takeDocument() {
        if window != nil, let document {
            document.bringToFront(self)
            showDocument()
        }
    }

    /// Gives the document the look of this view and shows it, unless another view shows it.
    ///
    /// - Returns: Whether this view shows the document.
    @discardableResult
    package func showDocument() -> Bool {
        guard let document, let appearance else {
            return false
        }
        guard document.startShowing(in: self) else {
            layout = nil
            return false
        }
        if !isAppearanceApplied || document.appearance?.style !== appearance.style {
            document.setAppearance(appearance)
            isAppearanceApplied = true
        }
        sizeWithoutDocument = nil
        layout = document.storage?.layout
        return true
    }

    /// Turns the view empty because another one shows its document.
    ///
    /// The view keeps its height, so that a list does not close the row while it moves to the other
    /// view.
    func letGoOfDocument() {
        sizeWithoutDocument = layout.map { CGSize(width: $0.width, height: $0.height) }
        isAppearanceApplied = false
        layout = nil
    }

    /// Returns the height of the document at a width that a view around this one proposes, or `nil`
    /// without a document.
    ///
    /// A view that turned empty returns the height that it had, and the document's at other widths.
    ///
    /// - Parameters:
    ///   - width: The proposed width in points.
    ///   - measuresCopy: Whether to measure a copy of a document that another view shows with other
    ///     fonts or spacing, or that has been drawn at another width outside a list. Otherwise the
    ///     result is the height that the document has, as
    ///     ``DocumentLayout/height(forProposedWidth:)`` returns it.
    /// - Returns: The height in points.
    package func height(
        forProposedWidth width: CGFloat,
        measuresCopy: Bool = false
    ) -> CGFloat? {
        if let sizeWithoutDocument, sizeWithoutDocument.width == width {
            return sizeWithoutDocument.height
        }
        guard let layout = layout ?? document?.storage?.layout else {
            return nil
        }
        guard measuresCopy, let document, let appearance else {
            return layout.height(forProposedWidth: width)
        }
        if document.appearance?.style === appearance.style {
            let height = layout.height(forProposedWidth: width)
            if layout.width == width || layout.estimatesNewWidths {
                return height
            }
        }
        return document.height(measuredAtWidth: width, in: appearance)
    }
}
