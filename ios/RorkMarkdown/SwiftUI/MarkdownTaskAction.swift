public import SwiftUI

/// A task in the text of a Markdown view, such as `- [ ] Buy milk`.
public struct MarkdownTask: Equatable, Sendable {
    /// Whether the box of the task has a check mark.
    public let isChecked: Bool

    /// The place of the marker in the text of the view, which is `[ ]`, `[x]` or `[X]`.
    ///
    /// The range is also valid in a text that goes on after the one that the view shows. If your text
    /// can have changed before the marker, use ``toggle(in:)``, which checks that.
    public let markerRange: Range<String.Index>

    /// The text up to the end of the marker.
    private let textThroughMarker: Substring

    /// Creates a task from its place in a text, such as for a test of your action.
    ///
    /// The result is `nil` if the range holds something other than the characters `[ ]`, `[x]` or
    /// `[X]`. The initializer does not parse the text, so it does not tell whether the marker starts a
    /// list item.
    ///
    /// - Parameters:
    ///   - markerRange: The place of the marker.
    ///   - text: The text that holds the marker.
    public init?(markerRange: Range<String.Index>, in text: String) {
        guard markerRange.upperBound <= text.endIndex,
            markerRange.lowerBound.samePosition(in: text) != nil,
            markerRange.upperBound.samePosition(in: text) != nil
        else {
            return nil
        }
        switch Array(text.utf8[markerRange]) {
        case Array("[ ]".utf8): isChecked = false
        case Array("[x]".utf8), Array("[X]".utf8): isChecked = true
        default: return nil
        }
        self.markerRange = markerRange
        textThroughMarker = text[..<markerRange.upperBound]
    }

    /// Checks or unchecks the task in a text.
    ///
    /// Call it with the text that you pass to the view. The text can have grown at its end since the
    /// reader tapped the box. If it differs before that, the task could be another one, so the method
    /// leaves the text as it is.
    ///
    /// - Parameter text: The text to change.
    /// - Returns: Whether the text changed. It is `false` if the text up to the end of the marker is
    ///   not the one that the reader saw.
    @discardableResult
    public func toggle(in text: inout String) -> Bool {
        guard let markerRange = located(in: text)?.markerRange else {
            return false
        }
        let mark = text.utf8.index(after: markerRange.lowerBound)
        text.replaceSubrange(mark..<text.utf8.index(after: mark), with: isChecked ? " " : "x")
        return true
    }

    /// Returns the task with its place in a text that starts like the task's own, or `nil` if the
    /// text differs up to the end of the marker.
    func located(in text: String) -> MarkdownTask? {
        guard ReplyDocument.utf8(of: text, startsWith: textThroughMarker) else {
            return nil
        }
        let end = text.utf8.index(text.startIndex, offsetBy: textThroughMarker.utf8.count)
        return MarkdownTask(markerRange: text.utf8.index(end, offsetBy: -3)..<end, in: text)
    }

    /// Returns whether a text starts like the text that the reader saw, up to the end of the line
    /// with the task.
    ///
    /// The last line of a text can be longer by now, because it grows while the text streams in. Any
    /// other line has to end where it did. Another text can have the same marker in the same place,
    /// such as the next message that a view shows, and its line then differs.
    func hasSameLine(in text: String) -> Bool {
        let shown = textThroughMarker.base
        let lineBreak = shown.utf8[markerRange.upperBound...].firstIndex {
            $0 == UInt8(ascii: "\n") || $0 == UInt8(ascii: "\r")
        }
        let end = lineBreak.map(shown.utf8.index(after:)) ?? shown.endIndex
        return ReplyDocument.utf8(of: text, startsWith: shown[..<end])
    }

    /// Returns whether two tasks have the same place after the same text and are both checked or both
    /// not.
    ///
    /// The comparison goes by the bytes of the text up to the end of the marker, and not by the text
    /// after it.
    public static func == (first: MarkdownTask, second: MarkdownTask) -> Bool {
        first.textThroughMarker.utf8.elementsEqual(second.textThroughMarker.utf8)
    }
}

extension View {
    /// Runs an action when the reader taps the box of a task in the Markdown views inside this view.
    ///
    /// Without the modifier, a box only shows whether the task is done. With it, a tap on the box or
    /// beside it runs the action, and so does VoiceOver, where the task becomes a toggle.
    ///
    /// The view does not change the box itself. It shows what its text says, so change the text in
    /// the action and pass it to the view. If only boxes differ from the text before, everything else
    /// stays as it is, such as the selection and the place of the reader.
    ///
    /// ```swift
    /// Markdown(note.text)
    ///     .markdownTaskAction { task in
    ///         task.toggle(in: &note.text)
    ///     }
    /// ```
    ///
    /// The action gets the task that the finger landed on, also if the text grew before the finger
    /// lifted. It does not run if the text up to that box changed in the meantime. In a text that
    /// still streams in, change the text that you add the stream to, or the next piece brings the old
    /// box back.
    ///
    /// The area around a box that reacts is 44 points wide and ends where the text of the item starts.
    /// It reaches at most 8 points past the edge of the view, so it is a little narrower in a list at
    /// that edge. It is 44 points high where no text and no other box is closer.
    ///
    /// If several of these modifiers apply to a Markdown view, the closest one sets the action.
    ///
    /// - Parameter action: Runs with the task whose box the reader tapped.
    /// - Returns: A view whose Markdown views run the action.
    public func markdownTaskAction(
        _ action: @escaping @MainActor (_ task: MarkdownTask) -> Void
    ) -> some View {
        modifier(TaskActionModifier(action: action))
    }
}

/// The newest closure that runs when the reader taps the box of a task.
///
/// The environment holds this object and not the closure. SwiftUI cannot compare two closures, so
/// each update of the app's view would update every Markdown view that reads the closure.
@MainActor
package final class MarkdownTaskAction {
    package typealias Action = @MainActor (MarkdownTask) -> Void

    package fileprivate(set) var action: Action

    package init(_ action: @escaping Action) {
        self.action = action
    }
}

private struct TaskActionModifier: ViewModifier {
    @State private var taskAction: MarkdownTaskAction
    private let action: MarkdownTaskAction.Action

    init(action: @escaping MarkdownTaskAction.Action) {
        self.action = action
        _taskAction = State(initialValue: MarkdownTaskAction(action))
    }

    func body(content: Content) -> some View {
        taskAction.action = action
        return content.environment(\.markdownTaskAction, taskAction)
    }
}

extension EnvironmentValues {
    @Entry var markdownTaskAction: MarkdownTaskAction?
}

/// What the boxes in a Markdown view do, which is the app's action for the tasks of the document
/// that the view shows.
@MainActor
package struct TaskResponder {
    private let document: ReplyDocument
    private let taskAction: MarkdownTaskAction

    package init(document: ReplyDocument, taskAction: MarkdownTaskAction) {
        self.document = document
        self.taskAction = taskAction
    }

    /// Returns the task whose box the reader sees.
    ///
    /// - Parameters:
    ///   - markerStart: The UTF-16 offset of the task's marker in the text on the screen.
    ///   - isChecked: Whether the box on the screen has a check mark.
    /// - Returns: The task, or `nil` if the box on the screen is older than the text.
    func task(markedAt markerStart: Int, isChecked: Bool) -> MarkdownTask? {
        document.task(markedAt: markerStart).flatMap { $0.isChecked == isChecked ? $0 : nil }
    }

    /// Runs the action for a task that the reader saw, unless the newest text no longer has it.
    ///
    /// - Returns: Whether the action ran.
    @discardableResult
    func perform(_ task: MarkdownTask) -> Bool {
        guard let task = document.latest(task) else {
            return false
        }
        taskAction.action(task)
        return true
    }
}
