public import SwiftUI

extension View {
    /// Sets whether the Markdown views inside this view stop moving the scroll view around them.
    ///
    /// When its text changes, a Markdown view sets the content offset of the scroll view so that
    /// the reader keeps following the end, or so that the text at the top of the visible area stays
    /// in place. The views also follow the end when the host adds other content below a document
    /// that has changed, such as a row of buttons, until the reader touches the scroll view.
    ///
    /// Disable this if the host sets the content offset itself, as a chat does whose collection
    /// view layout keeps the end in place, because two owners would undo each other's moves.
    /// Following the end is then the host's job, and so is keeping text in place that the reader
    /// has selected.
    ///
    /// In a `UITableView`, the Markdown views only follow the end, once the reader or your app has
    /// scrolled to it. A scroll view with too little content to scroll therefore stays at its top
    /// as a document grows past the bottom edge. In all other cases the views leave the content
    /// offset to the table view, which sets it as its rows change their heights.
    ///
    /// ```swift
    /// cell.contentConfiguration = UIHostingConfiguration {
    ///     Markdown(message.text, isComplete: !message.isWriting)
    ///         .markdownScrollAdjustmentDisabled()
    /// }
    /// ```
    ///
    /// - Parameter disabled: Whether the Markdown views leave the content offset alone. The value
    ///   can change while they show a document. When it changes to `false`, the views keep the
    ///   place that the reader has at the next change.
    /// - Returns: A view whose Markdown views move their scroll view only if `disabled` is `false`.
    public func markdownScrollAdjustmentDisabled(_ disabled: Bool = true) -> some View {
        environment(\.markdownDisablesScrollAdjustment, disabled)
    }
}

extension EnvironmentValues {
    @Entry var markdownDisablesScrollAdjustment = false
}
