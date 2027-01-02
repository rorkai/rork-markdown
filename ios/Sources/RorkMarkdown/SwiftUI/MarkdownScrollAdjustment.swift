public import SwiftUI

/// Which moves of the scroll view around them the Markdown views make.
///
/// Choose one with ``SwiftUICore/View/markdownScrollAdjustment(_:)``.
public struct MarkdownScrollAdjustment: Equatable, Sendable {
    private enum Moves {
        case all, scrollPosition, none
    }

    private let moves: Moves

    /// Whether the Markdown views move the scroll view at all.
    var keepsScrollPosition: Bool {
        moves != .none
    }

    /// Whether the app moves the scroll view to its end as the text grows.
    var leavesEndToHost: Bool {
        moves == .scrollPosition
    }

    /// The Markdown views move the scroll view, to keep the reader's text in place and to follow the
    /// end for a reader who is there.
    ///
    /// When its text changes, a Markdown view sets the content offset so that the reader keeps
    /// following the end, or so that the text at the top of the visible area stays in place. The views
    /// also follow the end when the app adds other content below a document that has changed, such as a
    /// row of buttons, until the reader touches the scroll view.
    ///
    /// A scroll view opens at its top, even if its text is still growing. A reader follows the end once the
    /// scroll view reaches it, or once a text grows while all of the content fits on the screen.
    ///
    /// In a `UITableView`, the Markdown views only follow the end, once the reader or your app has
    /// scrolled to it. A scroll view with too little content to scroll therefore stays at its top
    /// as a document grows past the bottom edge. When the table view takes a new width, for example
    /// because the phone turns, they also keep the text at the top of the visible area in place. In
    /// all other cases the views leave the content offset to the table view, which sets it as its rows
    /// change their heights.
    public static let automatic = MarkdownScrollAdjustment(moves: .all)

    /// The Markdown views move the scroll view to keep the reader's text in place, and your app moves it
    /// to follow the end.
    ///
    /// Use this if your app follows a growing text in its own way, for example with an animation. A
    /// reader is at the end from the moment when the scroll view reaches the end of its content. That
    /// lasts until the reader scrolls up, or until your app scrolls to above the end that the scroll
    /// view had reached. The views leave the scroll view alone all that time, also while your app is
    /// still moving it to an end that has grown. While a finger is on the scroll view, and once the
    /// reader has selected text, the views keep the text in place as they do for any other reader.
    ///
    /// The views do move it for that reader if the scroll view gets another width, for example because
    /// the phone turns. They keep the end in place until the documents on the screen have their
    /// heights for the new width, but for at most 30 frames after UIKit's animation. Pause your own
    /// scrolling during the turn.
    ///
    /// In a `UITableView`, the views do nothing, because the table view keeps the place itself.
    public static let scrollPosition = MarkdownScrollAdjustment(moves: .scrollPosition)

    /// Only your app moves the scroll view.
    ///
    /// Use this if your app or its layout sets the content offset for every change, because two owners
    /// would undo each other's moves. Following the end is then the job of your app, and so is keeping
    /// text in place, also text that the reader has selected.
    public static let never = MarkdownScrollAdjustment(moves: .none)
}

extension View {
    /// Sets which moves of the scroll view around them the Markdown views inside this view make.
    ///
    /// The default is ``MarkdownScrollAdjustment/automatic``. A chat that glides to its end as a reply
    /// grows leaves only that to the app.
    ///
    /// ```swift
    /// cell.contentConfiguration = UIHostingConfiguration {
    ///     Markdown(message.text, isComplete: message.isComplete)
    ///         .markdownScrollAdjustment(.scrollPosition)
    /// }
    /// ```
    ///
    /// Give all Markdown views in a scroll view the same value.
    ///
    /// - Parameter adjustment: The moves that the views make. The value can change while they show a
    ///   document. If the views begin to move the scroll view, they keep the place that the reader has
    ///   at the next change.
    /// - Returns: A view whose Markdown views make only these moves.
    public func markdownScrollAdjustment(_ adjustment: MarkdownScrollAdjustment) -> some View {
        environment(\.markdownScrollAdjustment, adjustment)
    }
}

extension EnvironmentValues {
    @Entry var markdownScrollAdjustment = MarkdownScrollAdjustment.automatic
}
