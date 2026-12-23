public import SwiftUI

/// Whether the menu of a link to a web page shows a preview of the page.
public struct MarkdownLinkPreviewBehavior: Equatable, Sendable {
    private let showsPreviews: Bool

    /// The menu shows a preview of the page, which loads it.
    public static let enabled = MarkdownLinkPreviewBehavior(showsPreviews: true)

    /// The menu shows the address of the page and loads nothing.
    public static let disabled = MarkdownLinkPreviewBehavior(showsPreviews: false)
}

extension View {
    /// Sets whether the menu of a link shows a preview of the web page that the link opens.
    ///
    /// A long press or a right click on a link opens the menu. Previews are off by default, so the
    /// menu shows the address, and the reader sees where the link goes before anything loads. A
    /// share sheet that opens from the menu shows the address too.
    ///
    /// With `.enabled`, the menu of an `http` or `https` address shows the page instead, and the
    /// share sheet its title and icon, as in a text view. The preview loads the page as soon as the
    /// reader presses the link, before your `openURL` action runs, so that action cannot refuse the
    /// address. Whoever writes the text also chooses the address, and an address can carry a part
    /// of the conversation to its server. The compact menu of a right click has no preview and
    /// shows the address in both cases.
    ///
    /// ```swift
    /// Markdown(message.text)
    ///     .markdownLinkPreviews(.enabled)
    /// ```
    ///
    /// - Parameter behavior: `.enabled` to show previews, or `.disabled`.
    /// - Returns: A view whose Markdown views show or leave out the previews.
    public func markdownLinkPreviews(_ behavior: MarkdownLinkPreviewBehavior) -> some View {
        environment(\.markdownLinkPreviewBehavior, behavior)
    }
}

extension EnvironmentValues {
    @Entry var markdownLinkPreviewBehavior = MarkdownLinkPreviewBehavior.disabled
}
