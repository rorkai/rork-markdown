public import SwiftUI

extension View {
    /// Sets whether the reader can select and copy the text of the Markdown views inside this
    /// view.
    ///
    /// The copy button of a code block copies the block's code either way. A code block style
    /// hides the button with `headerVisibility(.hidden)`.
    ///
    /// Selection is on by default. A long press or a double tap selects a word and shows the edit
    /// menu, and the reader drags the handles to select more of the same view's text. Entries of
    /// your app join that menu with ``SwiftUICore/View/markdownEditMenu(_:)``.
    ///
    /// VoiceOver cannot select text in the view. It offers Copy, or the entries of your app's menu,
    /// as actions of the text that it reads, and it has none of them where selection is off.
    ///
    /// The copied text joins the blocks with empty lines, and list markers and numbers stay in it.
    /// The pasteboard holds it as HTML too, so an app that pastes formatted text keeps headings,
    /// lists, tables and bold text. A link keeps its address when it opens a web page, a mail or a
    /// phone call. In both forms an image is its alternative text, and the box of a task is the
    /// character ☑ or ☐.
    ///
    /// Words from inside one paragraph, heading or table cell keep only their own formatting, so
    /// that they paste into a line. Text without any formatting is copied as plain text only.
    ///
    /// Turn selection off where a long press on the text should reach a gesture of an enclosing
    /// view, such as a context menu. A long press on a link opens the link's own menu either way.
    ///
    /// A Markdown view that keeps a growing reply at the end of a scroll view stops doing so
    /// while the reader touches the scroll view or holds a selection in it, so the selected text
    /// stays where it is. A scroll view with `.defaultScrollAnchor(.bottom, for: .initialOffset)`
    /// still follows the end on its own until the reader drags it. On the iOS 26.5 and 27.2
    /// simulators, text that the reader selects at the end of a streaming reply then moves up
    /// with each update (2026-12-13). Selecting text above the end, or after the reply is
    /// complete, works as usual.
    ///
    /// ```swift
    /// Markdown(message.text)
    ///     .markdownTextSelection(.disabled)
    /// ```
    ///
    /// - Parameter selectability: `.enabled` to let the reader select text, or `.disabled`.
    /// - Returns: A view whose Markdown views allow or prevent selection.
    public func markdownTextSelection<Selectability: TextSelectability>(
        _ selectability: Selectability
    ) -> some View {
        environment(\.markdownAllowsTextSelection, Selectability.allowsSelection)
    }
}

extension EnvironmentValues {
    @Entry var markdownAllowsTextSelection = true
}
